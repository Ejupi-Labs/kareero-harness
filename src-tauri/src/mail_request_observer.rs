use provider_connections::gmail::RequestObservation;

#[derive(Clone, Copy, Default)]
pub(crate) struct Operation {
    number: u64,
    attempt: Option<[u8; 32]>,
}

pub(crate) enum DispatchOutcome {
    Accepted,
    NotSent,
    Uncertain,
}

impl Operation {
    pub(crate) fn new() -> Self {
        Self {
            number: platform::next_operation(),
            attempt: None,
        }
    }

    pub(crate) fn claimed(self, attempt: &str) -> Self {
        let bound = Self {
            attempt: platform::attempt_tag(self.number, attempt),
            ..self
        };
        bound.record("claim_committed");
        bound
    }

    pub(crate) fn preflight_entered(self) {
        self.record("preflight_entered");
    }

    pub(crate) fn preflight_finished(self, verified: bool) {
        self.record(if verified {
            "preflight_passed"
        } else {
            "preflight_refused"
        });
    }

    pub(crate) fn dispatch_entered(self) {
        self.record("dispatch_entered");
    }

    pub(crate) fn dispatch_timed_out(self) {
        self.record("dispatch_timed_out");
    }

    pub(crate) fn dispatch_finished(self, outcome: DispatchOutcome) {
        self.record(match outcome {
            DispatchOutcome::Accepted => "accepted",
            DispatchOutcome::NotSent => "not_sent",
            DispatchOutcome::Uncertain => "uncertain",
        });
    }

    pub(crate) fn observe_request(self, request: RequestObservation) {
        let name = match (self.attempt.is_some(), request) {
            (false, RequestObservation::TokenHandoff) => "preflight_token",
            (false, RequestObservation::IdentityHandoff) => "preflight_identity",
            (true, RequestObservation::TokenHandoff) => "dispatch_token",
            (true, RequestObservation::IdentityHandoff) => "dispatch_identity",
            (_, RequestObservation::SendHandoff) => "send",
            (_, RequestObservation::FinalExpiryRefused) => "final_expiry_refused",
            // The record counts requests, and none was made.
            (_, RequestObservation::ConnectionNeverOpened) => return,
        };
        self.record(name);
    }

    fn record(self, name: &'static str) {
        if self.number != 0 {
            platform::record(self, name);
        }
    }
}

/// Arm the inherited witness after any executable handoff and before the product starts.
/// Missing or invalid observation inputs have no effect on product behavior.
pub fn start() {
    platform::start();
}

#[cfg(target_os = "linux")]
pub(crate) fn calibration_descriptors() -> Option<[std::os::fd::RawFd; 2]> {
    platform::activation().map(|(socket, watermark, _)| [socket, watermark])
}

#[cfg(target_os = "linux")]
pub(crate) fn is_armed() -> bool {
    platform::is_armed()
}

#[cfg(target_os = "linux")]
pub(crate) fn calibration_sealed() -> bool {
    platform::calibration_sealed()
}

#[cfg(not(target_os = "linux"))]
mod platform {
    use super::Operation;

    pub(super) fn start() {}
    pub(super) fn next_operation() -> u64 {
        0
    }
    pub(super) fn attempt_tag(_: u64, _: &str) -> Option<[u8; 32]> {
        None
    }
    pub(super) fn record(_: Operation, _: &'static str) {}
}

#[cfg(target_os = "linux")]
mod platform {
    use super::Operation;
    use sha2::{Digest, Sha256};
    use std::{
        fmt::{self, Write},
        mem::{size_of, zeroed},
        os::{
            fd::{AsRawFd, FromRawFd, OwnedFd, RawFd},
            unix::net::UnixDatagram,
        },
        ptr::{NonNull, null_mut},
        sync::{
            OnceLock,
            atomic::{AtomicU64, Ordering::SeqCst},
        },
    };

    const ACTIVATION: &str = "KAREERO_MAIL_OBSERVATION";
    const PACKET_BYTES: usize = 192;
    static OBSERVER: OnceLock<Observer> = OnceLock::new();

    // The independently owned, size-sealed mapping stays readable after process exit.
    // In particular, a dropped final event or a late event cannot make a partial log complete.
    #[repr(C)]
    struct Watermark {
        owner: AtomicU64,
        records: AtomicU64,
        lost: AtomicU64,
        terminal: AtomicU64,
    }

    struct Mapping(NonNull<Watermark>);

    // Access to the shared, aligned mapping is exclusively through atomic fields.
    unsafe impl Send for Mapping {}
    unsafe impl Sync for Mapping {}

    impl Mapping {
        fn new(fd: RawFd) -> Option<Self> {
            let required = libc::F_SEAL_SHRINK | libc::F_SEAL_GROW | libc::F_SEAL_SEAL;
            // Validate the descriptor and exact sealed length before creating the mapping.
            let seals = unsafe { libc::fcntl(fd, libc::F_GET_SEALS) };
            let mut stat: libc::stat = unsafe { zeroed() };
            if seals < 0
                || seals & required != required
                || unsafe { libc::fstat(fd, &mut stat) } != 0
                || stat.st_size != size_of::<Watermark>() as libc::off_t
            {
                return None;
            }
            let ptr = unsafe {
                libc::mmap(
                    null_mut(),
                    size_of::<Watermark>(),
                    libc::PROT_READ | libc::PROT_WRITE,
                    libc::MAP_SHARED,
                    fd,
                    0,
                )
            };
            if ptr == libc::MAP_FAILED {
                return None;
            }
            NonNull::new(ptr.cast()).map(Self)
        }

        fn counters(&self) -> &Watermark {
            // mmap provides suitable alignment and the sealed descriptor fixes the length.
            unsafe { self.0.as_ref() }
        }
    }

    impl Drop for Mapping {
        fn drop(&mut self) {
            unsafe { libc::munmap(self.0.as_ptr().cast(), size_of::<Watermark>()) };
        }
    }

    struct Observer {
        socket: UnixDatagram,
        watermark: Mapping,
        scope: String,
        operations: AtomicU64,
    }

    struct Packet {
        bytes: [u8; PACKET_BYTES],
        length: usize,
    }

    impl Write for Packet {
        fn write_str(&mut self, value: &str) -> fmt::Result {
            let end = self.length.checked_add(value.len()).ok_or(fmt::Error)?;
            let target = self.bytes.get_mut(self.length..end).ok_or(fmt::Error)?;
            target.copy_from_slice(value.as_bytes());
            self.length = end;
            Ok(())
        }
    }

    fn descriptor(value: &str) -> Option<RawFd> {
        value.parse().ok().filter(|fd| *fd > 2)
    }

    fn duplicate(fd: RawFd) -> Option<OwnedFd> {
        let copy = unsafe { libc::fcntl(fd, libc::F_DUPFD_CLOEXEC, 3) };
        if copy < 0 {
            return None;
        }
        // F_DUPFD_CLOEXEC returned a new descriptor owned by this process.
        Some(unsafe { OwnedFd::from_raw_fd(copy) })
    }

    fn socket_option(fd: RawFd, name: libc::c_int) -> Option<libc::c_int> {
        let mut value: libc::c_int = 0;
        let mut length = size_of::<libc::c_int>() as libc::socklen_t;
        let result = unsafe {
            libc::getsockopt(
                fd,
                libc::SOL_SOCKET,
                name,
                (&mut value as *mut libc::c_int).cast(),
                &mut length,
            )
        };
        (result == 0 && length as usize == size_of::<libc::c_int>()).then_some(value)
    }

    pub(super) fn activation() -> Option<(RawFd, RawFd, String)> {
        let setting = std::env::var(ACTIVATION).ok()?;
        let mut fields = setting.split(':');
        let (socket_fd, watermark_fd, scope) = (
            descriptor(fields.next()?)?,
            descriptor(fields.next()?)?,
            fields.next()?,
        );
        if fields.next().is_some()
            || socket_fd == watermark_fd
            || scope.len() != 32
            || !scope
                .bytes()
                .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
        {
            return None;
        }
        Some((socket_fd, watermark_fd, scope.to_owned()))
    }

    fn inherit() -> Option<Observer> {
        let (socket_fd, watermark_fd, scope) = activation()?;
        if socket_option(socket_fd, libc::SO_TYPE) != Some(libc::SOCK_DGRAM)
            || socket_option(socket_fd, libc::SO_DOMAIN) != Some(libc::AF_UNIX)
        {
            return None;
        }
        let socket = UnixDatagram::from(duplicate(socket_fd)?);
        socket.peer_addr().ok()?;
        let watermark = Mapping::new(watermark_fd)?;
        // Only this producer receives the capability. Child processes require independent slots.
        for fd in [socket_fd, watermark_fd] {
            if unsafe { libc::fcntl(fd, libc::F_SETFD, libc::FD_CLOEXEC) } != 0 {
                return None;
            }
        }
        let counters = watermark.counters();
        if counters.records.load(SeqCst) != 0
            || counters.lost.load(SeqCst) != 0
            || counters.terminal.load(SeqCst) != 0
            || counters
                .owner
                .compare_exchange(0, u64::from(std::process::id()), SeqCst, SeqCst)
                .is_err()
        {
            counters.lost.fetch_add(1, SeqCst);
            return None;
        }
        Some(Observer {
            socket,
            watermark,
            scope,
            operations: AtomicU64::new(0),
        })
    }

    fn monotonic_ns() -> Option<u64> {
        let mut clock: libc::timespec = unsafe { zeroed() };
        if unsafe { libc::clock_gettime(libc::CLOCK_MONOTONIC, &mut clock) } != 0 {
            return None;
        }
        u64::try_from(clock.tv_sec)
            .ok()?
            .checked_mul(1_000_000_000)?
            .checked_add(u64::try_from(clock.tv_nsec).ok()?)
    }

    impl Observer {
        fn packet(
            &self,
            operation: Operation,
            kind: &'static str,
            seq: u64,
            time: u64,
        ) -> Result<Packet, fmt::Error> {
            let mut packet = Packet {
                bytes: [0; PACKET_BYTES],
                length: 0,
            };
            write!(
                packet,
                "1 {} {seq} {time} {} {kind} ",
                self.scope, operation.number
            )?;
            if let Some(tag) = operation.attempt {
                for byte in tag {
                    write!(packet, "{byte:02x}")?;
                }
            } else {
                packet.write_char('-')?;
            }
            Ok(packet)
        }

        fn emit(&self, operation: Operation, kind: &'static str) -> Option<u64> {
            let counters = self.watermark.counters();
            let seq = counters.records.fetch_add(1, SeqCst) + 1;
            let Some(time) = monotonic_ns() else {
                counters.lost.fetch_add(1, SeqCst);
                return None;
            };
            let Ok(packet) = self.packet(operation, kind, seq, time) else {
                counters.lost.fetch_add(1, SeqCst);
                return None;
            };
            // Never wait on the independent reader. The shared counter records every loss.
            let sent = unsafe {
                libc::send(
                    self.socket.as_raw_fd(),
                    packet.bytes.as_ptr().cast(),
                    packet.length,
                    libc::MSG_DONTWAIT | libc::MSG_NOSIGNAL,
                )
            };
            if sent != packet.length as isize {
                counters.lost.fetch_add(1, SeqCst);
                return None;
            }
            Some(seq)
        }
    }

    extern "C" fn process_exit() {
        if let Some(observer) = OBSERVER.get()
            && let Some(sequence) = observer.emit(Operation::default(), "terminal")
        {
            observer
                .watermark
                .counters()
                .terminal
                .store(sequence, SeqCst);
        }
    }

    pub(super) fn start() {
        if let Some(observer) = inherit()
            && OBSERVER.set(observer).is_ok()
            && let Some(observer) = OBSERVER.get()
        {
            if unsafe { libc::atexit(process_exit) } != 0 {
                observer.watermark.counters().lost.fetch_add(1, SeqCst);
            }
            observer.emit(Operation::default(), "start");
        }
    }

    pub(super) fn next_operation() -> u64 {
        OBSERVER
            .get()
            .map_or(0, |observer| observer.operations.fetch_add(1, SeqCst) + 1)
    }

    pub(super) fn is_armed() -> bool {
        OBSERVER.get().is_some_and(|observer| {
            let counters = observer.watermark.counters();
            counters.records.load(SeqCst) == 1 && counters.lost.load(SeqCst) == 0
        })
    }

    pub(super) fn calibration_sealed() -> bool {
        OBSERVER.get().is_some_and(|observer| {
            observer
                .emit(Operation::default(), "calibration_sealed")
                .is_some()
        })
    }

    pub(super) fn attempt_tag(operation: u64, attempt: &str) -> Option<[u8; 32]> {
        let observer = OBSERVER.get().filter(|_| operation != 0)?;
        let mut digest = Sha256::new();
        digest.update(observer.scope.as_bytes());
        digest.update(attempt.as_bytes());
        Some(digest.finalize().into())
    }

    pub(super) fn record(operation: Operation, name: &'static str) {
        if let Some(observer) = OBSERVER.get() {
            observer.emit(operation, name);
        }
    }
}
