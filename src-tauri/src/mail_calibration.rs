//! Explicit installed calibration entry. The ordinary desktop never uses this route.

mod topology;

use crate::{goal_agent, mail_request_observer};
use provider_connections::gmail::local_calibration::LocalCalibration;
use std::{
    fs,
    io::Read,
    mem::size_of,
    net::{Ipv4Addr, SocketAddr, TcpListener},
    os::{
        fd::{AsRawFd, FromRawFd, OwnedFd, RawFd},
        unix::{
            fs::{MetadataExt, OpenOptionsExt},
            net::UnixStream,
        },
    },
    path::{Path, PathBuf},
    time::Duration,
};

const ACTIVATION: &str = "KAREERO_LOCAL_MAIL_CALIBRATION";
const ARGUMENT: &str = "--verify-local-mail";

#[derive(Clone, Copy, Eq, PartialEq)]
pub(crate) enum Case {
    Accepted,
    LostReply,
    LocalRefusal,
    TokenRefusal,
    PreflightOnly,
    BeforeDispatch,
    HeldDispatch,
    FinalExpiry,
    TransportFailure,
    Cold,
    Quiet,
}

impl Case {
    fn parse(value: &str) -> Option<Self> {
        Some(match value {
            "accepted" => Self::Accepted,
            "lost-reply" => Self::LostReply,
            "local-refusal" => Self::LocalRefusal,
            "token-refusal" => Self::TokenRefusal,
            "preflight-only" => Self::PreflightOnly,
            "before-dispatch" => Self::BeforeDispatch,
            "held-dispatch" => Self::HeldDispatch,
            "final-expiry" => Self::FinalExpiry,
            "transport-failure" => Self::TransportFailure,
            "cold" => Self::Cold,
            "quiet" => Self::Quiet,
            _ => return None,
        })
    }
}

struct Activation {
    profile: RawFd,
    receiver: RawFd,
    release: RawFd,
    operator: u32,
    scope: String,
}

fn activation(value: &str) -> Option<Activation> {
    let mut fields = value.split(':');
    let profile: RawFd = fields.next()?.parse().ok()?;
    let receiver: RawFd = fields.next()?.parse().ok()?;
    let release: RawFd = fields.next()?.parse().ok()?;
    let operator: u32 = fields.next()?.parse().ok()?;
    let scope = fields.next()?;
    if fields.next().is_some()
        || profile <= 2
        || receiver <= 2
        || release <= 2
        || profile == receiver
        || profile == release
        || receiver == release
        || operator <= 1
        || scope.len() != 32
        || !scope
            .bytes()
            .all(|c| matches!(c, b'0'..=b'9' | b'a'..=b'f'))
    {
        return None;
    }
    Some(Activation {
        profile,
        receiver,
        release,
        operator,
        scope: scope.to_owned(),
    })
}

fn namespaced_path(pid: u32, leaf: &str) -> PathBuf {
    PathBuf::from(format!("/proc/{pid}/{leaf}"))
}

fn same_file(left: &Path, right: &Path) -> bool {
    match (fs::metadata(left), fs::metadata(right)) {
        (Ok(left), Ok(right)) => left.dev() == right.dev() && left.ino() == right.ino(),
        _ => false,
    }
}

fn descriptor_path(fd: RawFd) -> PathBuf {
    PathBuf::from(format!("/proc/self/fd/{fd}"))
}

fn duplicate(fd: RawFd) -> Option<OwnedFd> {
    let copied = unsafe { libc::fcntl(fd, libc::F_DUPFD_CLOEXEC, 3) };
    if copied < 0 {
        return None;
    }
    // The returned descriptor belongs to this process.
    Some(unsafe { OwnedFd::from_raw_fd(copied) })
}

fn socket_option<T: Default>(fd: RawFd, name: libc::c_int) -> Option<T> {
    let mut value = T::default();
    let mut length = size_of::<T>() as libc::socklen_t;
    // Linux initializes the complete scalar for the supported options used below.
    let result = unsafe {
        libc::getsockopt(
            fd,
            libc::SOL_SOCKET,
            name,
            (&mut value as *mut T).cast(),
            &mut length,
        )
    };
    (result == 0 && length as usize == size_of::<T>()).then_some(value)
}

fn closed_ipv4_scope(devices: &str, routes: &str) -> bool {
    let rows = devices.lines().collect::<Vec<_>>();
    if rows.len() != 3
        || !rows[0].starts_with("Inter-")
        || !rows[1].trim_start().starts_with("face |")
    {
        return false;
    }
    let Some((name, counters)) = rows[2].split_once(':') else {
        return false;
    };
    let counters = counters.split_ascii_whitespace().collect::<Vec<_>>();
    // procfs pads some header columns with spaces before their tab separators.
    let columns = [
        "Iface",
        "Destination",
        "Gateway",
        "Flags",
        "RefCnt",
        "Use",
        "Metric",
        "Mask",
        "MTU",
        "Window",
        "IRTT",
    ];
    let mut routes = routes.lines();
    name.trim() == "lo"
        && counters.len() == 16
        && counters.iter().all(|value| value.parse::<u64>().is_ok())
        && routes
            .next()
            .is_some_and(|line| line.split_ascii_whitespace().eq(columns))
        && routes.all(|line| line.trim().is_empty())
}

fn closed_ipv6_scope(routes: &str) -> bool {
    routes.lines().all(|row| {
        let fields = row.split_ascii_whitespace().collect::<Vec<_>>();
        fields.len() == 10
            && fields[9] == "lo"
            && fields[..9]
                .iter()
                .all(|field| field.bytes().all(|byte| byte.is_ascii_hexdigit()))
            && (fields[1] != "00"
                || u32::from_str_radix(fields[8], 16).is_ok_and(|flags| flags & 0x200 != 0))
    })
}

fn has_closed_network(config: &Activation) -> Option<()> {
    let devices = fs::read_to_string("/proc/self/net/dev").ok()?;
    let routes = fs::read_to_string("/proc/self/net/route").ok()?;
    let ipv6 = fs::read_to_string("/proc/self/net/ipv6_route").ok()?;
    if !closed_ipv4_scope(&devices, &routes)
        || !closed_ipv6_scope(&ipv6)
        || !same_file(
            Path::new("/proc/self/ns/net"),
            &namespaced_path(config.operator, "ns/net"),
        )
        || !same_file(
            Path::new("/proc/self/ns/pid"),
            &namespaced_path(config.operator, "ns/pid"),
        )
    {
        return None;
    }
    // A socket inherited from some other network namespace cannot establish the route.
    let local = unsafe { libc::socket(libc::AF_INET, libc::SOCK_STREAM | libc::SOCK_CLOEXEC, 0) };
    if local < 0 {
        return None;
    }
    // The probe socket is never used for a connection.
    let local = unsafe { OwnedFd::from_raw_fd(local) };
    let expected = socket_option::<u64>(local.as_raw_fd(), libc::SO_NETNS_COOKIE)?;
    (expected != 0
        && socket_option::<u64>(config.receiver, libc::SO_NETNS_COOKIE) == Some(expected))
    .then_some(())
}

fn owned_operator(config: &Activation) -> bool {
    let uid = unsafe { libc::geteuid() };
    if uid == 0 || unsafe { libc::getppid() } != config.operator as libc::pid_t {
        return false;
    }
    let ordinary_status = |path: &Path| {
        let Ok(status) = fs::read_to_string(path) else {
            return false;
        };
        let field = |key| status.lines().find_map(|line| line.strip_prefix(key));
        field("Uid:").is_some_and(|values| {
            let expected = uid.to_string();
            values.split_ascii_whitespace().eq([expected.as_str(); 4])
        }) && ["CapEff:", "CapPrm:", "CapAmb:"]
            .into_iter()
            .all(|key| field(key).is_some_and(|value| value.trim() == "0000000000000000"))
    };
    ordinary_status(Path::new("/proc/self/status"))
        && ordinary_status(&namespaced_path(config.operator, "status"))
        && [config.profile, config.receiver].into_iter().all(|fd| {
            same_file(
                &descriptor_path(fd),
                &namespaced_path(config.operator, &format!("fd/{fd}")),
            )
        })
}

fn closed_descriptors(exact: &[RawFd]) -> bool {
    if !same_file(&descriptor_path(0), Path::new("/dev/null"))
        || [1, 2].into_iter().any(|fd| {
            !fs::metadata(descriptor_path(fd))
                .is_ok_and(|meta| meta.mode() & libc::S_IFMT == libc::S_IFIFO)
        })
    {
        return false;
    }
    let installed = || -> Option<Vec<RawFd>> {
        fs::read_dir("/proc/self/fd")
            .ok()?
            .map(|entry| entry.ok()?.file_name().to_str()?.parse::<RawFd>().ok())
            .collect()
    };
    // read_dir's own descriptor is closed before the checks below.
    installed().is_some_and(|fds| {
        fds.into_iter().all(|fd| {
            fd <= 2
                || exact.contains(&fd)
                || (unsafe { libc::fcntl(fd, libc::F_GETFD) } < 0
                    && std::io::Error::last_os_error().raw_os_error() == Some(libc::EBADF))
        })
    })
}

#[derive(Default)]
#[repr(C)]
struct Peer {
    pid: libc::pid_t,
    uid: libc::uid_t,
    gid: libc::gid_t,
}

fn release_channel(config: &Activation) -> Option<UnixStream> {
    if socket_option::<libc::c_int>(config.release, libc::SO_DOMAIN) != Some(libc::AF_UNIX)
        || socket_option::<libc::c_int>(config.release, libc::SO_TYPE) != Some(libc::SOCK_SEQPACKET)
    {
        return None;
    }
    let peer = socket_option::<Peer>(config.release, libc::SO_PEERCRED)?;
    if peer.pid != config.operator as libc::pid_t || peer.uid != unsafe { libc::geteuid() } {
        return None;
    }
    let channel = UnixStream::from(duplicate(config.release)?);
    channel
        .set_read_timeout(Some(Duration::from_secs(3)))
        .ok()?;
    Some(channel)
}

struct Guard {
    profile: fs::File,
    root: PathBuf,
    receiver: TcpListener,
    release: UnixStream,
}

fn guard(config: &Activation, cold: bool) -> Option<Guard> {
    let descriptors = mail_request_observer::calibration_descriptors()?;
    let exact = [
        config.profile,
        config.receiver,
        config.release,
        descriptors[0],
        descriptors[1],
    ];
    if exact
        .iter()
        .enumerate()
        .any(|(index, fd)| exact[..index].contains(fd))
        || [
            "DBUS_SESSION_BUS_ADDRESS",
            "DBUS_SYSTEM_BUS_ADDRESS",
            "SSH_AUTH_SOCK",
        ]
        .iter()
        .any(|key| std::env::var_os(key).is_some())
        || !owned_operator(config)
        || !closed_descriptors(&exact)
    {
        return None;
    }
    has_closed_network(config)?;
    if socket_option::<libc::c_int>(config.receiver, libc::SO_DOMAIN) != Some(libc::AF_INET)
        || socket_option::<libc::c_int>(config.receiver, libc::SO_TYPE) != Some(libc::SOCK_STREAM)
        || socket_option::<libc::c_int>(config.receiver, libc::SO_PROTOCOL)
            != Some(libc::IPPROTO_TCP)
        || socket_option::<libc::c_int>(config.receiver, libc::SO_ACCEPTCONN) != Some(1)
    {
        return None;
    }
    let receiver = TcpListener::from(duplicate(config.receiver)?);
    let SocketAddr::V4(address) = receiver.local_addr().ok()? else {
        return None;
    };
    if *address.ip() != Ipv4Addr::LOCALHOST || address.port() < 1024 {
        return None;
    }
    let root = PathBuf::from(std::env::var_os("XDG_DATA_HOME")?);
    let descriptor = descriptor_path(config.profile);
    // Reopen the inherited directory to lock a distinct open file description.
    let profile = fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_DIRECTORY | libc::O_CLOEXEC)
        .open(&descriptor)
        .ok()?;
    let metadata = fs::metadata(&descriptor).ok()?;
    let parent = fs::metadata(root.parent()?).ok()?;
    let uid = unsafe { libc::geteuid() };
    if root.file_name()?.to_str()? != "mail-calibration"
        || !root.is_absolute()
        || fs::canonicalize(&root).ok()? != root
        || !same_file(&root, &descriptor)
        || metadata.mode() & (libc::S_IFMT | 0o7777) != (libc::S_IFDIR | 0o700)
        || metadata.uid() != uid
        || parent.mode() & (libc::S_IFMT | 0o7777) != (libc::S_IFDIR | 0o700)
        || parent.uid() != uid
        || unsafe { libc::flock(profile.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } != 0
        || (!cold && fs::read_dir(&root).ok()?.next().is_some())
    {
        return None;
    }
    // This guard only reduces the privileges of the dedicated fixture process.
    if unsafe { libc::prctl(libc::PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0) } != 0 || !topology::seal() {
        return None;
    }
    Some(Guard {
        profile,
        root,
        receiver,
        release: release_channel(config)?,
    })
}

/// Returns a generic refusal for any invalid or incomplete explicit fixture activation.
pub fn run_if_requested() -> Option<u8> {
    let mut args = std::env::args_os().skip(1);
    if args.next().as_deref() != Some(std::ffi::OsStr::new(ARGUMENT)) {
        return None;
    }
    let mut run = || -> Option<()> {
        let action = Case::parse(args.next()?.to_str()?)?;
        if args.next().is_some() {
            return None;
        }
        let config = activation(&std::env::var(ACTIVATION).ok()?)?;
        let Guard {
            profile: _profile,
            root,
            receiver,
            mut release,
        } = guard(&config, action == Case::Cold)?;
        mail_request_observer::start();
        if !mail_request_observer::is_armed() || !mail_request_observer::calibration_sealed() {
            return None;
        }
        let mut received = [0; 33];
        let count = release.read(&mut received).ok()?;
        if received.get(..count)? != config.scope.as_bytes() {
            return None;
        }
        drop(release);
        let route =
            LocalCalibration::from_bound_receiver(receiver, action == Case::LocalRefusal).ok()?;
        let summary = tauri::async_runtime::block_on(goal_agent::mail_calibration::run(
            &root,
            &config.scope,
            action,
            &route,
        ))
        .ok()?;
        println!("{summary}");
        Some(())
    };
    Some(if run().is_some() { 0 } else { 2 })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn explicit_fixture_scope_rejects_repeated_fds_or_arbitrary_destination() {
        let scope = "1".repeat(32);
        assert!(activation(&format!("3:4:5:27:{scope}")).is_some());
        for value in [
            format!("3:4:4:27:{scope}"),
            format!("3:4:5:1:{scope}"),
            format!("3:4:5:27:{scope}:example.invalid"),
            format!("3:4:5:27:{scope}00"),
        ] {
            assert!(activation(&value).is_none());
        }
        assert!(Case::parse("https://example.invalid").is_none());
    }

    #[test]
    fn routes_must_have_one_readable_loopback_and_no_active_default() {
        let devices = "Inter-| Receive\n face |bytes\n lo: 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0\n";
        let routes =
            "Iface\tDestination\tGateway\tFlags\tRefCnt\tUse\tMetric\tMask\tMTU\tWindow\tIRTT\n";
        assert!(closed_ipv4_scope(devices, routes));
        assert!(!closed_ipv4_scope(
            &format!("{devices}unexpected row\n"),
            routes
        ));
        assert!(!closed_ipv4_scope(
            devices,
            &format!("{routes}eth0\t00000000\n")
        ));
        let disabled = "00000000000000000000000000000000 00 00000000000000000000000000000000 00 00000000000000000000000000000000 ffffffff 00000001 00000000 00200200 lo";
        assert!(closed_ipv6_scope(disabled));
        assert!(!closed_ipv6_scope(
            &disabled.replace("00200200", "00200000")
        ));
        assert!(!closed_ipv6_scope(&disabled.replace(" lo", " eth0")));
    }

    #[test]
    fn empty_ipv4_route_table_requires_exact_columns_and_no_entries() {
        let devices = "Inter-| Receive\n face |bytes\n lo: 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0\n";
        let header = "Iface\tDestination\tGateway \tFlags\tRefCnt\tUse\tMetric\tMask\t\tMTU\tWindow\tIRTT                                                       \n";
        assert!(closed_ipv4_scope(devices, header));
        for invalid in [
            String::new(),
            header.replace("Gateway", "Missing"),
            header.replace("Gateway ", "Gateway\u{a0}"),
            header.replace("Flags\tRefCnt", "RefCnt\tFlags"),
            header.replace("\tWindow", ""),
            header.replace("IRTT", "IRTT Extra"),
            format!("{header}lo\t00000000\t00000000\t0001\t0\t0\t0\t00000000\t0\t0\t0\n"),
        ] {
            assert!(!closed_ipv4_scope(devices, &invalid), "{invalid:?}");
        }
    }
}
