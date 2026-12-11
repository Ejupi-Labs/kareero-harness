//! The native call only records facts it already owns. The collector and log
//! writer can fail or stall without participating in the wait or cleanup.

use super::*;
use crate::launcher_timing_evidence::{
    Case, Disposition, EXPECTED, MAX_RECORD_BYTES, MAX_RECORDS, Phase, Receipt, ReplyAtDecision,
    compare, inventory, phase_record, reply_at_decision, timeout_expected,
};
use serde_json::{Value, json};
use std::{
    net::{Ipv4Addr, SocketAddrV4, UdpSocket},
    os::windows::io::{FromRawHandle, OwnedHandle},
    process::{Child, ChildStderr, ChildStdout},
    sync::{
        Arc, OnceLock,
        atomic::{AtomicBool, AtomicU32, Ordering},
        mpsc,
    },
};

const SHORT_TIMEOUT: Duration = Duration::from_millis(50);
const COLLECTOR_BOUND: Duration = Duration::from_secs(36);
const READBACK_BOUND: Duration = Duration::from_secs(1);
const REQUEST: &[u8] = br#"{"action":"observe_worker"}"#;

#[derive(Default)]
struct HeldChild {
    pid: AtomicU32,
    progress: OnceLock<ChildStderr>,
    stdout: OnceLock<ChildStdout>,
    finished: AtomicBool,
}

#[derive(Default)]
pub(super) struct NativeTrace {
    held: Arc<HeldChild>,
    pub(super) spawn_requested: Option<Instant>,
    spawn_returned: Option<Instant>,
    pub(super) input: Option<(bool, Instant, Instant)>,
    pub(super) exit: Option<(Instant, Option<i32>)>,
    pub(super) reply: Option<(Instant, bool, bool)>,
    pub(super) timeout: Option<(Instant, Instant, TimeoutInput)>,
    pub(super) kill: Option<(Instant, bool)>,
    pub(super) reap: Option<(Instant, bool)>,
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
        self.held.pid.store(child.id(), Ordering::Release);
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
    fn OpenProcess(access: u32, inherit: i32, pid: u32) -> *mut std::ffi::c_void;
    fn QueryFullProcessImageNameW(
        handle: *mut std::ffi::c_void,
        flags: u32,
        name: *mut u16,
        size: *mut u32,
    ) -> i32;
    fn IsWow64Process2(handle: *mut std::ffi::c_void, process: *mut u16, native: *mut u16) -> i32;
}

fn matches_native_image(pid: u32, expected: &Path) -> Option<bool> {
    const QUERY_LIMITED_INFORMATION: u32 = 0x1000;
    const ARM64: u16 = 0xaa64;
    // Open only the child ID supplied by the actual Command. This takes no
    // write/terminate access. The observer discards unproved child identity.
    let handle = unsafe { OpenProcess(QUERY_LIMITED_INFORMATION, 0, pid) };
    if handle.is_null() {
        return None;
    }
    // OpenProcess returned an owned process handle.
    let handle = unsafe { OwnedHandle::from_raw_handle(handle) };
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
    image: Option<(Instant, bool)>,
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
        let pid = held.pid.load(Ordering::Acquire);
        if pid != 0
            && evidence.image.is_none()
            && let Some(expected) = expected
        {
            evidence.image =
                matches_native_image(pid, expected).map(|value| (Instant::now(), value));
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

fn fixture(case: Case, port: u16, nonce: &str) -> String {
    if case == Case::ShortTimeout {
        return "Start-Sleep -Seconds 10".into();
    }
    // The test-owned socket has no blocking send, flush, handshake or retry.
    // This uses only loopback, an unpredictable per-call key, and fixed fields.
    let setup = r#"
$request = [Console]::In.ReadLine() | ConvertFrom-Json
if ($request.action -cne 'observe_worker') { exit 19 }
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
        Case::NonzeroExit => "exit 7",
        Case::DelayedOwnedReply => {
            r#"
$delayStart = TimingMicros
Start-Sleep -Milliseconds 8200
$delayFinish = TimingMicros
Send-TimingPhase 'delay_start' $delayStart
Send-TimingPhase 'delay_finish' $delayFinish
[Console]::WriteLine('"owned"')
Send-TimingPhase 'reply_emitted' (TimingMicros)
"#
        }
        Case::LookupStall => "[Console]::Error.WriteLine('lookup'); Start-Sleep -Seconds 60",
        Case::ShortTimeout => unreachable!(),
    };
    setup
        .replace("TIMING_PORT", &port.to_string())
        .replace("TIMING_NONCE", nonce)
        + body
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
    if !observed
        .image
        .is_some_and(|(at, matched)| matched && at < deadline)
    {
        return (None, ReplyAtDecision::Unavailable);
    }
    let ready = observed.phases[0].is_some_and(|(at, _)| at < deadline);
    let expected = match case {
        Case::NonzeroExit if ready && !observed.invalid_phases => trace
            .exit
            .filter(|(at, code)| *at < deadline && *code == Some(7))
            .map(|_| Outcome::Failed(BootstrapStage::SchedulerExit)),
        Case::DelayedOwnedReply if ready && !observed.invalid_phases => {
            let measured_delay = observed.phases[1].zip(observed.phases[2]).is_some_and(
                |((_, start), (at, end))| at < deadline && end.saturating_sub(start) >= 8_200_000,
            );
            let emitted = observed.phases[3].is_some_and(|(at, _)| at < deadline);
            let exited = trace
                .exit
                .is_some_and(|(at, code)| at < deadline && code == Some(0));
            let decoded = trace.reply.is_some_and(|(at, _, ok)| {
                ok && at < deadline && trace.exit.is_some_and(|(exit, _)| exit <= at)
            });
            (measured_delay && emitted && exited && decoded).then_some(Outcome::Owned)
        }
        Case::LookupStall | Case::ShortTimeout => {
            let Some((pending, decision, input)) = trace.timeout else {
                return (None, ReplyAtDecision::Unavailable);
            };
            // These fixed scripts have no stdout reply operation on any path.
            // A positively observed reply defeats that source-based proof.
            let reply = reply_at_decision(observed.reply_seen, decision, true);
            let phase_matches = match (case, input) {
                (Case::ShortTimeout, TimeoutInput::Disabled) => true,
                (
                    Case::LookupStall,
                    TimeoutInput::Complete(Some(BootstrapStage::SchedulerLookupTimeout)),
                ) => {
                    !observed.invalid_phases
                        && ready
                        && observed.lookup.is_some_and(|at| at < deadline)
                }
                _ => false,
            };
            let reaped = trace
                .kill
                .zip(trace.reap)
                .is_some_and(|((kill, _), (reap, ok))| decision <= kill && kill <= reap && ok);
            return (
                timeout_expected(
                    pending <= decision && deadline <= decision,
                    reply,
                    reaped,
                    phase_matches.then_some(input.stage()),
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

fn publish(case: Case, event: &'static str, values: Value) {
    let record = json!({"launcher_timing":event, "case":case, "evidence":values});
    if let Ok(mut bytes) = serde_json::to_vec(&record)
        && bytes.len() < MAX_RECORD_BYTES
    {
        bytes.push(b'\n');
        let _ = std::io::stderr().lock().write_all(&bytes);
    }
}

fn publish_start(case: Case) {
    let token = |byte: u8| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.');
    publish(
        case,
        "start",
        json!({
            "run": allowed_environment("GITHUB_RUN_ID", 16, |b| b.is_ascii_digit()),
            "attempt": allowed_environment("GITHUB_RUN_ATTEMPT", 8, |b| b.is_ascii_digit()),
            "revision": allowed_environment("GITHUB_SHA", 40, |b| b.is_ascii_hexdigit()),
            "job": allowed_environment("GITHUB_JOB", 24, token),
        }),
    );
    publish(
        case,
        "runner",
        json!({
            "image": allowed_environment("ImageOS", 32, token),
            "version": allowed_environment("ImageVersion", 24, token),
            "arch": std::env::consts::ARCH,
            "expected": EXPECTED,
        }),
    );
}

fn publish_terminal(
    case: Case,
    trace: NativeTrace,
    observed: ChildEvidence,
    actual: Outcome,
    expected: Option<Outcome>,
    reply: ReplyAtDecision,
) {
    let offset = |value| {
        trace
            .spawn_requested
            .and_then(|origin| after(origin, value))
    };
    publish(
        case,
        "native_input",
        json!({
            "spawn_requested": trace.spawn_requested.is_some(), "spawn_returned_us": trace.spawn_returned.and_then(offset),
            "input": trace.input.map(|(wrote, origin, deadline)| (wrote, offset(origin), offset(deadline))),
            "image": observed.image.map(|(at, matches)| (offset(at), matches)),
        }),
    );
    publish(
        case,
        "child_phases",
        json!({
            "phases": observed.phases.map(|phase| phase.map(|(at, child)| (offset(at), child))),
            "invalid": observed.invalid_phases, "early_lookup_us": observed.lookup.and_then(offset),
        }),
    );
    publish(
        case,
        "native_timeout",
        json!({
            "decision": trace.timeout.map(|(pending, decision, input)| (offset(pending), offset(decision), capture_label(input))),
            "reply": reply, "reply_seen_us": observed.reply_seen.and_then(offset),
            "absence_basis": (reply == ReplyAtDecision::Absent).then_some("fixed_no_reply_fixture"),
        }),
    );
    publish(
        case,
        "native_exit",
        json!({
            "exit": trace.exit.map(|(at, code)| (offset(at), code)),
            "reply": trace.reply.map(|(at, available, decoded)| (offset(at), available, decoded)),
            "kill": trace.kill.map(|(at, ok)| (offset(at), ok)), "reap": trace.reap.map(|(at, ok)| (offset(at), ok)),
        }),
    );
    let disposition = compare(expected, actual);
    let (_, state) = inventory(&[
        (case, Receipt::Started),
        (
            case,
            Receipt::Terminal {
                phases_complete: expected.is_some(),
            },
        ),
    ])
    .into_iter()
    .find(|(entry, _)| *entry == case)
    .expect("fixed timing case");
    publish(
        case,
        "terminal",
        json!({"actual":actual, "expected":expected,"disposition":disposition,"inventory":state}),
    );
}

fn normalized_result(result: std::result::Result<Observation, BootstrapStage>) -> Outcome {
    match result.and_then(Observation::into_state) {
        Ok((RegistrationState::Owned, None)) => Outcome::Owned,
        Ok(_) => Outcome::OtherReply,
        Err(stage) => Outcome::Failed(stage),
    }
}

fn run(case: Case) {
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
    let (observed, readback) = mpsc::sync_channel(1);
    let _ = thread::Builder::new().spawn(move || {
        publish_start(case);
        let phases = collect(case, &held, socket, &nonce, expected_image.as_deref());
        let _ = observed.try_send(phases);
    });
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
    let phases = readback.recv_timeout(READBACK_BOUND).unwrap_or_default();
    let (expected, reply) = evidence_expected(case, &trace, &phases);
    let disposition = compare(expected, actual);
    let (published, publication) = mpsc::sync_channel(1);
    let _ = thread::Builder::new().spawn(move || {
        publish_terminal(case, trace, phases, actual, expected, reply);
        let _ = published.try_send(());
    });
    let logged = publication.recv_timeout(READBACK_BOUND).is_ok();
    assert!(
        logged && disposition == Disposition::Verified,
        "{case:?} evidence: {disposition:?}; actual: {actual:?}"
    );
}

#[test]
fn powershell_exit_has_attributed_readiness_and_terminal_code() {
    run(Case::NonzeroExit);
}

#[test]
fn powershell_delayed_owned_reply_decodes_within_the_entry_budget() {
    run(Case::DelayedOwnedReply);
}

#[test]
fn powershell_short_timeout_has_no_required_readiness() {
    run(Case::ShortTimeout);
}

#[test]
fn powershell_lookup_stall_uses_the_exact_final_progress_snapshot() {
    run(Case::LookupStall);
    let code = BootstrapStage::SchedulerLookupTimeout.exit_code(COMMAND_TIMEOUT);
    let failure = crate::from_task_result(code as u32).unwrap();
    assert_eq!(failure.stage, BootstrapStage::SchedulerLookupTimeout);
    assert_eq!(failure.elapsed_ms, 8000);
}

#[test]
fn powershell_reaps_at_timeout_while_diagnostic_observer_is_held() {
    let (release, blocked) = mpsc::sync_channel(1);
    let (observer_started, ready) = mpsc::sync_channel(1);
    let mut trace = NativeTrace::default();
    let held = Arc::clone(&trace.held);
    let observer = thread::spawn(move || {
        let _ = observer_started.try_send(());
        blocked.recv_timeout(COLLECTOR_BOUND).ok()?;
        Some(collect(Case::ShortTimeout, &held, None, "", None))
    });
    ready
        .recv_timeout(READBACK_BOUND)
        .expect("the independent observer reached its hold");
    let result = powershell_reply::<Observation>(
        "Start-Sleep -Seconds 10",
        REQUEST,
        SHORT_TIMEOUT,
        false,
        Some(&mut trace),
    );
    let kept_held = !observer.is_finished();
    trace.held.finished.store(true, Ordering::Release);
    let _ = release.try_send(());
    assert!(kept_held && observer.join().unwrap().is_some());
    assert_eq!(result.err(), Some(BootstrapStage::SchedulerTimeout));
    let (input_ok, origin, deadline) = trace.input.unwrap();
    let (pending, decision, _) = trace.timeout.unwrap();
    let (kill, _) = trace.kill.unwrap();
    let (reap, reaped) = trace.reap.unwrap();
    assert!(
        input_ok
            && reaped
            && trace.spawn_requested.zip(trace.spawn_returned).is_some_and(
                |(requested, returned)| { requested <= returned && returned <= origin }
            )
            && origin < pending
            && pending <= decision
            && deadline <= decision
            && decision <= kill
            && kill <= reap
    );
    assert_eq!(deadline - origin, SHORT_TIMEOUT);
    assert_eq!(
        evidence_expected(Case::ShortTimeout, &trace, &ChildEvidence::default()).0,
        None
    );
}
