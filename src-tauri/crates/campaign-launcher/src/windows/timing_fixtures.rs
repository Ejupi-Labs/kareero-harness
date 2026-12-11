//! The native call only records facts it already owns. The collector and log
//! writer can fail or stall without participating in the wait or cleanup.

use super::*;
use crate::launcher_timing_evidence::{
    Case, Disposition, EXPECTED, MAX_RECORD_BYTES, MAX_RECORDS, NATIVE_STOP_EXIT_CODE, Phase,
    ReplyAtDecision, child_elapsed_fits_parent, compare, cutoff_stop_confirmed,
    delay_fits_process_lifetime, phase_record, reply_at_decision, sample_live_process,
    timeout_expected, write_record,
};
use serde_json::{Value, json};
use std::{
    io,
    net::{Ipv4Addr, SocketAddrV4, UdpSocket},
    os::windows::io::{AsHandle, OwnedHandle},
    process::{Child, ChildStderr, ChildStdout, ExitStatus},
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
};

const SHORT_TIMEOUT: Duration = Duration::from_millis(50);
const SHORT_FIXTURE_DWELL: Duration = Duration::from_secs(10);
const LOOKUP_FIXTURE_DWELL: Duration = Duration::from_secs(60);
const SCRIPTED_EXIT_CODE: i32 = 29;
const NATIVE_STOP_SOURCE: &str = "terminate_process";
const COLLECTOR_BOUND: Duration = Duration::from_secs(36);
const READBACK_BOUND: Duration = Duration::from_secs(1);
const REQUEST: &[u8] = br#"{"action":"observe_worker"}"#;
// Limit only these synthetic PowerShell tests to one fixture invocation lane.
// This is outside the measured native call and all diagnostic workers.
static FIXTURE_LANE: Mutex<()> = Mutex::new(());

#[derive(Default)]
struct HeldChild {
    process: OnceLock<OwnedHandle>,
    progress: OnceLock<ChildStderr>,
    stdout: OnceLock<ChildStdout>,
    finished: AtomicBool,
}

pub(super) struct TimeoutObservation {
    pub(super) pending: Instant,
    pub(super) threshold: Instant,
    pub(super) classified: Instant,
    pub(super) input: TimeoutInput,
}

struct NativeStop {
    requested: Instant,
    returned: Instant,
    accepted: bool,
}

#[derive(Default)]
pub(super) struct NativeTrace {
    held: Arc<HeldChild>,
    pub(super) spawn_requested: Option<Instant>,
    spawn_returned: Option<Instant>,
    pub(super) input: Option<(bool, Instant, Instant)>,
    pub(super) exit: Option<(Instant, Option<i32>)>,
    pub(super) reply: Option<(Instant, bool, bool)>,
    pub(super) timeout: Option<TimeoutObservation>,
    stop: Option<NativeStop>,
    reap: Option<(Instant, bool, Option<i32>)>,
}

impl NativeTrace {
    pub(super) fn spawned(&mut self, child: &mut Child) {
        self.spawn_returned = Some(Instant::now());
        // Preallocated, single-writer slots. The observer only calls get().
        if let Some(pipe) = child.stderr.take() {
            let _ = self.held.progress.set(pipe);
        }
        if let Some(pipe) = child.stdout.take() {
            let _ = self.held.stdout.set(pipe);
        }
        // One non-waiting duplication of the already-owned kernel object.
        // Never reopen a numeric PID or wait for the worker to acquire it.
        if let Ok(process) = child.as_handle().try_clone_to_owned() {
            let _ = self.held.process.set(process);
        }
    }

    pub(super) fn request_stop(&mut self, child: &Child) {
        let requested = Instant::now();
        // Use the original held handle and the same single OS request as
        // Child::kill, retaining its raw result before wrapper normalization.
        let accepted =
            unsafe { TerminateProcess(child.as_raw_handle(), NATIVE_STOP_EXIT_CODE as u32) != 0 };
        self.stop = Some(NativeStop {
            requested,
            returned: Instant::now(),
            accepted,
        });
    }

    pub(super) fn observe_reap(&mut self, result: &io::Result<ExitStatus>) {
        self.reap = Some((
            Instant::now(),
            result.is_ok(),
            result.as_ref().ok().and_then(ExitStatus::code),
        ));
    }

    fn proved_cutoff_stop(&self, classified: Instant, dwell: Duration) -> bool {
        let (Some(spawn), Some(stop), Some((reaped, true, code))) =
            (self.spawn_requested, self.stop.as_ref(), self.reap)
        else {
            return false;
        };
        classified <= stop.requested
            && stop.requested <= stop.returned
            && stop.returned <= reaped
            && reaped
                .checked_duration_since(spawn)
                .is_some_and(|elapsed| cutoff_stop_confirmed(stop.accepted, code, elapsed, dwell))
    }

    pub(super) fn progress(&self) -> Option<&ChildStderr> {
        self.held.progress.get()
    }

    pub(super) fn stdout(&self) -> Option<&ChildStdout> {
        self.held.stdout.get()
    }
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn WaitForSingleObject(handle: *mut std::ffi::c_void, millis: u32) -> u32;
    fn TerminateProcess(handle: *mut std::ffi::c_void, exit_code: u32) -> i32;
    fn QueryFullProcessImageNameW(
        handle: *mut std::ffi::c_void,
        flags: u32,
        name: *mut u16,
        size: *mut u32,
    ) -> i32;
    fn IsWow64Process2(handle: *mut std::ffi::c_void, process: *mut u16, native: *mut u16) -> i32;
}

fn process_is_pending(handle: &OwnedHandle) -> bool {
    const WAIT_TIMEOUT: u32 = 0x0000_0102;
    // Zero timeout checks this exact kernel object without waiting.
    (unsafe { WaitForSingleObject(handle.as_raw_handle(), 0) }) == WAIT_TIMEOUT
}

fn matches_native_image(handle: &OwnedHandle, expected: &Path) -> Option<bool> {
    const ARM64: u16 = 0xaa64;
    let mut name = [0; 32768];
    let mut size = name.len() as u32;
    let mut process = 0;
    let mut native = 0;
    // Output buffers and the process handle stay live for both calls.
    let queried = unsafe {
        QueryFullProcessImageNameW(handle.as_raw_handle(), 0, name.as_mut_ptr(), &mut size) != 0
            && IsWow64Process2(handle.as_raw_handle(), &mut process, &mut native) != 0
    };
    queried.then(|| {
        let actual = OsString::from_wide(&name[..size as usize]);
        actual
            .to_string_lossy()
            .eq_ignore_ascii_case(&expected.to_string_lossy())
            && native == ARM64
            && process == 0
    })
}

#[derive(Default)]
struct ChildEvidence {
    image: Option<(Instant, Instant, bool)>,
    lookup: Option<Instant>,
    phases: [Option<(Instant, u64)>; 4],
    invalid_phases: bool,
    reply_seen: Option<Instant>,
}

fn collect(
    case: Case,
    held: &HeldChild,
    socket: Option<UdpSocket>,
    nonce: &str,
    expected: Option<&Path>,
) -> ChildEvidence {
    let mut evidence = ChildEvidence::default();
    let mut records = 0;
    let mut next = 0;
    let end = Instant::now() + COLLECTOR_BOUND;
    loop {
        if evidence.image.is_none()
            && !held.finished.load(Ordering::Acquire)
            && let (Some(process), Some(expected)) = (held.process.get(), expected)
        {
            evidence.image = sample_live_process(
                process,
                process_is_pending,
                |held| matches_native_image(held, expected),
                Instant::now,
            );
        }
        // This is an independent early observation. The final classifier
        // records its own read on the native path and does not consult this.
        if case == Case::LookupStall
            && evidence.lookup.is_none()
            && !held.finished.load(Ordering::Acquire)
            && let Some(pipe) = held.progress.get()
            && let Ok(bytes) = pipe_snapshot(pipe, &mut [0; 256])
            && bytes
                .split_inclusive(|byte| *byte == b'\n')
                .any(|line| matches!(line, b"lookup\n" | b"lookup\r\n"))
        {
            evidence.lookup = Some(Instant::now());
        }
        if matches!(case, Case::LookupStall | Case::ShortTimeout)
            && evidence.reply_seen.is_none()
            && let Some(pipe) = held.stdout.get()
            && let Ok(bytes) = pipe_snapshot(pipe, &mut [0; 512])
            && serde_json::from_slice::<Observation>(bytes).is_ok()
        {
            evidence.reply_seen = Some(Instant::now());
        }
        while records <= MAX_RECORDS
            && let Some(socket) = &socket
        {
            let mut buffer = [0; MAX_RECORD_BYTES + 1];
            match socket.recv_from(&mut buffer) {
                Ok((length, sender)) => {
                    records += 1;
                    if records <= MAX_RECORDS
                        && sender.ip().is_loopback()
                        && let Some((phase, micros)) = phase_record(nonce, &buffer[..length])
                        && Phase::ORDER.get(next) == Some(&phase)
                        && (next == 0
                            || evidence.phases[next - 1]
                                .is_some_and(|(_, earlier)| micros >= earlier))
                    {
                        evidence.phases[next] = Some((Instant::now(), micros));
                        next += 1;
                    } else {
                        evidence.invalid_phases = true;
                    }
                }
                Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => break,
                Err(_) => {
                    evidence.invalid_phases = true;
                    records = MAX_RECORDS + 1;
                }
            }
        }
        if held.finished.load(Ordering::Acquire) || Instant::now() >= end {
            return evidence;
        }
        thread::sleep(Duration::from_millis(5));
    }
}

fn scripted_stall(dwell: Duration) -> String {
    // The test child has a bounded fallback, with an exit status distinct from
    // Windows Child::kill. Reap alone cannot qualify this scripted exit.
    format!(
        "Start-Sleep -Seconds {}; exit {SCRIPTED_EXIT_CODE}",
        dwell.as_secs()
    )
}

fn fixture(case: Case, port: u16, nonce: &str) -> String {
    if case == Case::ShortTimeout {
        return scripted_stall(SHORT_FIXTURE_DWELL);
    }
    // The test-owned socket has no blocking send, flush, handshake or retry.
    // This uses only loopback, an unpredictable per-call key, and fixed fields.
    let setup = r#"
$request = [Console]::In.ReadLine()
if ($request -cne 'TIMING_REQUEST') { exit 19 }
$timingSocket = $null
try {
    if (TIMING_PORT -ne 0) {
        $timingEndpoint = [Net.IPEndPoint]::new([Net.IPAddress]::Loopback, TIMING_PORT)
        $socket = [Net.Sockets.Socket]::new([Net.Sockets.AddressFamily]::InterNetwork, [Net.Sockets.SocketType]::Dgram, [Net.Sockets.ProtocolType]::Udp)
        $socket.Blocking = $false
        $timingSocket = $socket
    }
} catch {}
$timingClock = [Diagnostics.Stopwatch]::StartNew()
function Send-TimingPhase($phase, $micros) {
    if ($null -eq $timingSocket) { return }
    $bytes = [Text.Encoding]::ASCII.GetBytes(('TIMING_NONCE|{0}|{1}' -f $phase, $micros))
    try { [void]$timingSocket.SendTo($bytes, $timingEndpoint) } catch {}
}
function TimingMicros { [long][Math]::Floor($timingClock.Elapsed.TotalMilliseconds * 1000) }
Send-TimingPhase 'ready' (TimingMicros)
"#;
    let body = match case {
        Case::NonzeroExit => "exit 7".to_owned(),
        Case::DelayedOwnedReply => r#"
$delayStart = TimingMicros
Start-Sleep -Milliseconds 8200
$delayFinish = TimingMicros
Send-TimingPhase 'delay_start' $delayStart
Send-TimingPhase 'delay_finish' $delayFinish
[Console]::WriteLine('"owned"')
Send-TimingPhase 'reply_emitted' (TimingMicros)
"#
        .to_owned(),
        Case::LookupStall => format!(
            "[Console]::Error.WriteLine('lookup'); {}",
            scripted_stall(LOOKUP_FIXTURE_DWELL)
        ),
        Case::ShortTimeout => unreachable!(),
    };
    setup
        .replace("TIMING_PORT", &port.to_string())
        .replace("TIMING_NONCE", nonce)
        .replace(
            "TIMING_REQUEST",
            str::from_utf8(REQUEST).expect("fixed ASCII request"),
        )
        + &body
}

fn after(origin: Instant, at: Instant) -> Option<u64> {
    u64::try_from(at.checked_duration_since(origin)?.as_micros()).ok()
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
enum Outcome {
    Owned,
    OtherReply,
    Failed(BootstrapStage),
}

fn evidence_expected(
    case: Case,
    trace: &NativeTrace,
    observed: &ChildEvidence,
) -> (Option<Outcome>, ReplyAtDecision) {
    let Some((true, _, deadline)) = trace.input else {
        return (None, ReplyAtDecision::Unavailable);
    };
    let image_matches = observed.image.is_some_and(|(before, after, matched)| {
        matched
            && before <= after
            && after < deadline
            && trace.exit.is_none_or(|(terminal, _)| after <= terminal)
    });
    let phase_count = match case {
        Case::ShortTimeout => 0,
        Case::NonzeroExit | Case::LookupStall => 1,
        Case::DelayedOwnedReply => 4,
    };
    let lookup_matches = if case == Case::LookupStall {
        observed.lookup.is_some_and(|at| at < deadline)
    } else {
        observed.lookup.is_none()
    };
    let spawned = trace.spawn_returned;
    let phases_match = !observed.invalid_phases
        && lookup_matches
        && observed.phases[..phase_count].iter().all(|phase| {
            phase.is_some_and(|(received, elapsed)| {
                // A packet may arrive after exit, but its sample must fit the child's lifetime.
                let latest_sample = trace.exit.map_or(received, |(exit, _)| received.min(exit));
                received < deadline
                    && spawned
                        .and_then(|origin| after(origin, latest_sample))
                        .is_some_and(|upper| child_elapsed_fits_parent(elapsed, upper))
            })
        })
        && observed.phases[phase_count..].iter().all(Option::is_none);
    let expected = match case {
        Case::NonzeroExit if image_matches && phases_match => trace
            .exit
            .filter(|(at, code)| *at < deadline && *code == Some(7))
            .map(|_| Outcome::Failed(BootstrapStage::SchedulerExit)),
        Case::DelayedOwnedReply if image_matches && phases_match => {
            let measured_delay = if let (
                Some(spawn),
                Some((exit, _)),
                Some((_, start)),
                Some((finish_seen, finish)),
            ) =
                (spawned, trace.exit, observed.phases[1], observed.phases[2])
            {
                // The validated input is written after spawn returns. Both the
                // exit observation and finish receipt bound the child delay.
                after(spawn, exit.min(finish_seen))
                    .is_some_and(|upper| delay_fits_process_lifetime(start, finish, upper))
            } else {
                false
            };
            let exited = trace
                .exit
                .is_some_and(|(at, code)| at < deadline && code == Some(0));
            let decoded = trace.reply.is_some_and(|(at, _, ok)| {
                ok && at < deadline && trace.exit.is_some_and(|(exit, _)| exit <= at)
            });
            (measured_delay && exited && decoded).then_some(Outcome::Owned)
        }
        Case::LookupStall | Case::ShortTimeout => {
            let Some(timeout) = &trace.timeout else {
                return (None, ReplyAtDecision::Unavailable);
            };
            // These fixed scripts have no stdout reply operation on any path.
            // A positively observed reply defeats that source-based proof.
            let reply = reply_at_decision(observed.reply_seen, timeout.classified, true);
            let classifier_matches = matches!(
                (case, timeout.input),
                (Case::ShortTimeout, TimeoutInput::Disabled)
                    | (
                        Case::LookupStall,
                        TimeoutInput::Complete(Some(BootstrapStage::SchedulerLookupTimeout))
                    )
            );
            let dwell = if case == Case::ShortTimeout {
                SHORT_FIXTURE_DWELL
            } else {
                LOOKUP_FIXTURE_DWELL
            };
            return (
                timeout_expected(
                    timeout.pending <= timeout.threshold
                        && deadline <= timeout.threshold
                        && timeout.threshold <= timeout.classified,
                    reply,
                    trace.proved_cutoff_stop(timeout.classified, dwell),
                    (phases_match && classifier_matches && image_matches)
                        .then_some(timeout.input.stage()),
                )
                .map(Outcome::Failed),
                reply,
            );
        }
        _ => None,
    };
    (expected, ReplyAtDecision::Unavailable)
}

fn capture_label(input: TimeoutInput) -> (&'static str, Option<BootstrapStage>) {
    match input {
        TimeoutInput::Disabled => ("disabled", None),
        TimeoutInput::Unavailable(UnavailableSnapshot::ReadFailed) => ("unavailable", None),
        TimeoutInput::Unavailable(UnavailableSnapshot::OverLimit) => ("over_limit", None),
        TimeoutInput::Complete(stage) => ("complete", stage),
    }
}

fn allowed_environment(name: &str, max: usize, allowed: impl Fn(u8) -> bool) -> Option<String> {
    let value = std::env::var(name).ok()?;
    (!value.is_empty() && value.len() <= max && value.bytes().all(allowed)).then_some(value)
}

type Event = (&'static str, Value);
type TerminalEvents = [Event; 5];

struct Publication {
    events: mpsc::SyncSender<TerminalEvents>,
    result: mpsc::Receiver<bool>,
}

impl Publication {
    fn start(case: Case, mut writer: impl Write + Send + 'static) -> Self {
        let (events, pending) = mpsc::sync_channel::<TerminalEvents>(1);
        let (done, result) = mpsc::sync_channel(1);
        let _ = thread::Builder::new().spawn(move || {
            let start = start_events();
            let scope = (&start[0].1["run"], &start[0].1["attempt"]);
            let scope = scope.0.as_str().zip(scope.1.as_str()).map(|(run, attempt)| format!("{run}.{attempt}"));
            let mut written = true;
            let mut write = |(event, evidence): Event| {
                let record = json!({"launcher_timing":event, "case":case, "scope":scope, "evidence":evidence});
                // Attempt later records even if a previous record failed.
                written &= write_record(&mut writer, &record).is_ok();
            };
            start.into_iter().for_each(&mut write);
            if let Ok(events) = pending.recv_timeout(COLLECTOR_BOUND) {
                events.into_iter().for_each(&mut write);
                let _ = done.try_send(written);
            }
        });
        Self { events, result }
    }

    fn finish(self, events: TerminalEvents) -> bool {
        self.events.try_send(events).is_ok()
            && self.result.recv_timeout(READBACK_BOUND).unwrap_or(false)
    }
}

fn start_events() -> [Event; 2] {
    let token = |byte: u8| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.');
    [
        (
            "start",
            json!({
                "run": allowed_environment("GITHUB_RUN_ID", 16, |b| b.is_ascii_digit()),
                "attempt": allowed_environment("GITHUB_RUN_ATTEMPT", 8, |b| b.is_ascii_digit()),
                "revision": allowed_environment("GITHUB_SHA", 40, |b| b.is_ascii_hexdigit()),
                "job": allowed_environment("GITHUB_JOB", 24, token),
            }),
        ),
        (
            "runner",
            json!({
                "image": allowed_environment("ImageOS", 32, token),
                "version": allowed_environment("ImageVersion", 24, token),
                "arch": std::env::consts::ARCH,
                "case_count": EXPECTED.len(),
            }),
        ),
    ]
}

fn terminal_events(
    trace: &NativeTrace,
    observed: &ChildEvidence,
    actual: Outcome,
    expected: Option<Outcome>,
    reply: ReplyAtDecision,
) -> TerminalEvents {
    let offset = |value| {
        trace
            .spawn_requested
            .and_then(|origin| after(origin, value))
    };
    [
        (
            "native_input",
            json!({
                "spawn_requested": trace.spawn_requested.is_some(), "spawn_returned_us": trace.spawn_returned.and_then(offset),
                "input": trace.input.map(|(wrote, origin, deadline)| (wrote, offset(origin), offset(deadline))),
                "image": observed.image.map(|(before, after, matches)| (offset(before), offset(after), matches)),
            }),
        ),
        (
            "child_phases",
            json!({
                "phases": observed.phases.map(|phase| phase.map(|(at, child)| (offset(at), child))),
                "invalid": observed.invalid_phases, "early_lookup_us": observed.lookup.and_then(offset),
            }),
        ),
        (
            "native_timeout",
            json!({
                "decision": trace.timeout.as_ref().map(|t| (offset(t.pending), offset(t.threshold), offset(t.classified), capture_label(t.input))),
                "reply": reply, "reply_seen_us": observed.reply_seen.and_then(offset),
            }),
        ),
        (
            "native_exit",
            json!({
                "exit": trace.exit.map(|(at, code)| (offset(at), code)),
                "reply": trace.reply.map(|(at, available, decoded)| (offset(at), available, decoded)),
                "kill_requested": trace.stop.as_ref().and_then(|stop| offset(stop.requested)),
                "kill": trace.stop.as_ref().map(|stop| (offset(stop.returned), stop.accepted, NATIVE_STOP_SOURCE)),
                "reap": trace.reap.map(|(at, ok, code)| (offset(at), ok, code)),
            }),
        ),
        (
            "terminal",
            json!({"actual":actual, "expected":expected,"disposition":compare(expected, actual)}),
        ),
    ]
}

fn normalized_result(result: std::result::Result<Observation, BootstrapStage>) -> Outcome {
    match result.and_then(Observation::into_state) {
        Ok((RegistrationState::Owned, None)) => Outcome::Owned,
        Ok(_) => Outcome::OtherReply,
        Err(stage) => Outcome::Failed(stage),
    }
}

struct FixtureResult {
    trace: NativeTrace,
    observed: bool,
    logged: bool,
    actual: Outcome,
    expected: Option<Outcome>,
}

fn run_fixture(
    case: Case,
    writer: impl Write + Send + 'static,
    before_observing: impl FnOnce() + Send + 'static,
    after_arming: impl FnOnce(),
) -> FixtureResult {
    let socket = UdpSocket::bind(SocketAddrV4::new(Ipv4Addr::LOCALHOST, 0))
        .and_then(|socket| {
            socket.set_nonblocking(true)?;
            Ok(socket)
        })
        .ok();
    let port = socket
        .as_ref()
        .and_then(|socket| socket.local_addr().ok())
        .map_or(0, |address| address.port());
    let nonce = uuid::Uuid::new_v4().simple().to_string();
    let expected_image = system_powershell().ok();
    let script = fixture(case, port, &nonce);
    let mut trace = NativeTrace::default();
    let held = Arc::clone(&trace.held);
    let publication = Publication::start(case, writer);
    let (observed, readback) = mpsc::sync_channel(1);
    let _ = thread::Builder::new().spawn(move || {
        before_observing();
        let phases = collect(case, &held, socket, &nonce, expected_image.as_deref());
        let _ = observed.try_send(phases);
    });
    after_arming();
    let (budget, tracked) = match case {
        Case::NonzeroExit => (COMMAND_TIMEOUT, false),
        Case::DelayedOwnedReply => (ENTRY_TIMEOUT, true),
        Case::ShortTimeout => (SHORT_TIMEOUT, false),
        Case::LookupStall => (COMMAND_TIMEOUT, true),
    };
    let actual = normalized_result(powershell_reply(
        &script,
        REQUEST,
        budget,
        tracked,
        Some(&mut trace),
    ));
    trace.held.finished.store(true, Ordering::Release);
    let phases = readback.recv_timeout(READBACK_BOUND);
    let observed = phases.is_ok();
    let phases = phases.unwrap_or_default();
    let (expected, reply) = evidence_expected(case, &trace, &phases);
    let logged = publication.finish(terminal_events(&trace, &phases, actual, expected, reply));
    FixtureResult {
        trace,
        observed,
        logged,
        actual,
        expected,
    }
}

#[test]
fn automatic_windows_launcher_records_every_case_and_reports_all_failures() {
    let _lane = FIXTURE_LANE
        .lock()
        .unwrap_or_else(|poison| poison.into_inner());
    // These newly introduced cold PowerShell fixtures do not compete with one
    // another. Each still starts a fresh process with its original budget.
    let mut failures = Vec::new();
    for case in EXPECTED {
        let result = run_fixture(case, io::stderr(), || {}, || {});
        let disposition = compare(result.expected, result.actual);
        if !result.logged || disposition != Disposition::Verified {
            failures.push((case, result.logged, disposition, result.actual));
        }
    }
    let code = BootstrapStage::SchedulerLookupTimeout.exit_code(COMMAND_TIMEOUT);
    let failure = crate::from_task_result(code as u32).unwrap();
    assert_eq!(failure.stage, BootstrapStage::SchedulerLookupTimeout);
    assert_eq!(failure.elapsed_ms, 8000);
    assert!(
        failures.is_empty(),
        "(case, published, evidence, actual): {failures:?}"
    );
}

struct Gate {
    entered: mpsc::SyncSender<()>,
    release: mpsc::Receiver<()>,
    waiting: Arc<AtomicBool>,
}

impl Gate {
    fn hold(&self) {
        self.waiting.store(true, Ordering::Release);
        let _ = self.entered.try_send(());
        let _ = self.release.recv_timeout(COLLECTOR_BOUND);
        self.waiting.store(false, Ordering::Release);
    }
}

struct GatedWriter(Option<Gate>);

impl Write for GatedWriter {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if let Some(gate) = self.0.take() {
            gate.hold();
        }
        io::sink().write(bytes)
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

fn gate() -> (Gate, mpsc::Receiver<()>, mpsc::SyncSender<()>) {
    let (entered, ready) = mpsc::sync_channel(1);
    let (release, blocked) = mpsc::sync_channel(1);
    (
        Gate {
            entered,
            release: blocked,
            waiting: Arc::default(),
        },
        ready,
        release,
    )
}

#[test]
fn powershell_reaps_at_timeout_while_observer_and_log_write_are_held() {
    let _lane = FIXTURE_LANE
        .lock()
        .unwrap_or_else(|poison| poison.into_inner());
    let (observer, observer_ready, release_observer) = gate();
    let (writer, writer_ready, release_writer) = gate();
    let observer_waiting = Arc::clone(&observer.waiting);
    let writer_waiting = Arc::clone(&writer.waiting);
    let result = run_fixture(
        Case::ShortTimeout,
        GatedWriter(Some(writer)),
        move || observer.hold(),
        || {
            observer_ready
                .recv_timeout(READBACK_BOUND)
                .expect("the collector reached its hold");
            writer_ready
                .recv_timeout(READBACK_BOUND)
                .expect("the publisher reached its actual write");
        },
    );
    // Both gates stayed held through native return and bounded readback.
    let kept_held =
        observer_waiting.load(Ordering::Acquire) && writer_waiting.load(Ordering::Acquire);
    let _ = release_observer.try_send(());
    let _ = release_writer.try_send(());
    assert!(kept_held && !result.observed && !result.logged);
    assert_eq!(
        result.actual,
        Outcome::Failed(BootstrapStage::SchedulerTimeout)
    );
    assert_eq!(result.expected, None);
    let trace = result.trace;
    let (input_ok, origin, deadline) = trace.input.unwrap();
    let timeout = trace.timeout.as_ref().unwrap();
    assert!(
        input_ok
            && trace.proved_cutoff_stop(timeout.classified, SHORT_FIXTURE_DWELL)
            && trace
                .spawn_requested
                .zip(trace.spawn_returned)
                .is_some_and(|(requested, returned)| requested <= returned && returned <= origin)
            && origin <= timeout.pending
            && timeout.pending <= timeout.threshold
            && deadline <= timeout.threshold
            && timeout.threshold <= timeout.classified
    );
    assert_eq!(deadline - origin, SHORT_TIMEOUT);
}

#[test]
fn raw_stop_refuses_held_child_that_exited_with_the_stop_code_after_pending() {
    let _lane = FIXTURE_LANE
        .lock()
        .unwrap_or_else(|poison| poison.into_inner());
    let script = format!(
        "if ([Console]::In.ReadLine() -ceq 'release') {{ exit {NATIVE_STOP_EXIT_CODE} }}; exit {SCRIPTED_EXIT_CODE}"
    );
    let mut trace = NativeTrace {
        spawn_requested: Some(Instant::now()),
        ..Default::default()
    };
    let mut child = Command::new(system_powershell().unwrap())
        .args(["-NoProfile", "-NonInteractive", "-Command", &script])
        .creation_flags(NO_WINDOW)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let pending = child.try_wait().is_ok_and(|status| status.is_none());
    let pending_at = Instant::now();
    let released = child
        .stdin
        .take()
        .is_some_and(|mut input| input.write_all(b"release\n").is_ok());
    // Observe the same handle becoming signaled after release, without reaping
    // it or inserting a gate into the fixture's normal native wait path.
    const WAIT_OBJECT_0: u32 = 0;
    let signaled = unsafe { WaitForSingleObject(child.as_raw_handle(), 15_000) } == WAIT_OBJECT_0;
    let terminal_at = Instant::now();
    trace.request_stop(&child);
    trace.observe_reap(&child.wait());

    let stop = trace.stop.as_ref().unwrap();
    let (reaped, waited, code) = trace.reap.unwrap();
    assert!(pending && released && signaled && waited);
    assert_eq!(code, Some(NATIVE_STOP_EXIT_CODE));
    assert!(!stop.accepted);
    assert!(
        pending_at <= terminal_at
            && terminal_at <= stop.requested
            && stop.requested <= stop.returned
            && stop.returned <= reaped
    );
    assert!(!trace.proved_cutoff_stop(pending_at, LOOKUP_FIXTURE_DWELL));
}

#[test]
fn process_image_refuses_an_exited_held_handle_and_uses_a_live_handle() {
    let _lane = FIXTURE_LANE
        .lock()
        .unwrap_or_else(|poison| poison.into_inner());
    let path = system_powershell().unwrap();
    let mut exited = Command::new(&path)
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            "Start-Sleep -Seconds 30",
        ])
        .creation_flags(NO_WINDOW)
        .spawn()
        .unwrap();
    let old_handle = exited.as_handle().try_clone_to_owned().unwrap();
    exited.kill().unwrap();
    exited.wait().unwrap();
    let mut live = Command::new(&path)
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            "Start-Sleep -Seconds 30",
        ])
        .creation_flags(NO_WINDOW)
        .spawn()
        .unwrap();
    let live_handle = live.as_handle().try_clone_to_owned().unwrap();
    let sample = |handle| {
        sample_live_process(
            handle,
            process_is_pending,
            |held| matches_native_image(held, &path),
            Instant::now,
        )
    };
    let old_sample = sample(&old_handle);
    let live_sample = sample(&live_handle);
    let _ = live.kill();
    live.wait().unwrap();
    assert!(old_sample.is_none());
    assert!(live_sample.is_some_and(|(before, after, matched)| matched && before <= after));
}
