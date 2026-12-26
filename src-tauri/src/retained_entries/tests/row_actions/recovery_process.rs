use super::*;
use std::io::Read;
use std::os::fd::{AsFd, AsRawFd, OwnedFd};
use std::os::unix::{net::UnixStream, process::ExitStatusExt};
use std::process::{Child, Command, Stdio};
use std::time::Instant;

const TIMEOUT: Duration = Duration::from_secs(8);
const WRITE: u8 = 1;
const CHECK: u8 = 2;
const GUARDED_CHECK: u8 = 3;
const GUARDED_ACK: u8 = 4;
const CONTENDING_ACK: u8 = 5;
const IDENTIFIED: u8 = 10;
const PUBLISHED: u8 = 11;
const COMMITTED: u8 = 12;
const GUARD_HELD: u8 = 13;
const CONTINUE: u8 = 14;
const COMPLETE: u8 = 15;
const ACK_REVIEWED: u8 = 16;

struct Actor {
    process: Child,
    wire: UnixStream,
}

impl Drop for Actor {
    fn drop(&mut self) {
        if !matches!(self.process.try_wait(), Ok(Some(_))) {
            let _ = self.process.kill();
            let _ = self.process.wait();
        }
    }
}

fn bounded(socket: &UnixStream) {
    socket.set_read_timeout(Some(TIMEOUT)).unwrap();
    socket.set_write_timeout(Some(TIMEOUT)).unwrap();
}

fn receive(socket: &mut UnixStream) -> u8 {
    let mut value = [0];
    socket.read_exact(&mut value).unwrap();
    value[0]
}

fn uuid(socket: &mut UnixStream) -> Uuid {
    let mut bytes = [0; 16];
    socket.read_exact(&mut bytes).unwrap();
    let value = Uuid::from_bytes(bytes);
    assert_eq!(value.get_version_num(), 4);
    value
}

fn flag(value: u8) -> bool {
    match value {
        0 => false,
        1 => true,
        _ => panic!("invalid fixture selector"),
    }
}

impl Actor {
    fn start(f: &Fixture, mode: u8, agent: bool) -> Self {
        let (wire, inherited) = UnixStream::pair().unwrap();
        bounded(&wire);
        let module = module_path!().split_once("::").unwrap().1;
        let process = Command::new(std::env::current_exe().unwrap())
            .args(["--ignored", "--exact", &format!("{module}::recovery_actor")])
            .current_dir(f._temp.path())
            .stdin(Stdio::from(OwnedFd::from(inherited)))
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        let mut actor = Self { process, wire };
        actor.wire.write_all(&[mode, u8::from(agent)]).unwrap();
        actor.wire.write_all(f.first.as_bytes()).unwrap();
        actor
    }

    fn send_id(&mut self, value: Uuid) {
        self.wire.write_all(value.as_bytes()).unwrap();
    }

    fn send(&mut self, value: u8) {
        self.wire.write_all(&[value]).unwrap();
    }

    fn expect(&mut self, value: u8) {
        assert_eq!(receive(&mut self.wire), value);
    }

    fn killed_at_barrier(mut self) {
        assert!(self.process.try_wait().unwrap().is_none());
        self.process.kill().unwrap();
        assert_eq!(self.process.wait().unwrap().signal(), Some(libc::SIGKILL));
    }

    fn finish(mut self) {
        self.expect(COMPLETE);
        let deadline = Instant::now() + TIMEOUT;
        loop {
            if let Some(status) = self.process.try_wait().unwrap() {
                assert!(status.success());
                return;
            }
            assert!(Instant::now() < deadline, "recovery actor did not retire");
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

// This selected test only accepts an anonymous same-executable parent on a synthetic profile.
fn inherited() -> UnixStream {
    let socket = UnixStream::from(std::io::stdin().as_fd().try_clone_to_owned().unwrap());
    assert!(socket.local_addr().unwrap().is_unnamed() && socket.peer_addr().unwrap().is_unnamed());
    let mut peer = libc::ucred {
        pid: 0,
        uid: 0,
        gid: 0,
    };
    let mut size = std::mem::size_of_val(&peer).try_into().unwrap();
    // The initialized peer record is writable for exactly size bytes.
    assert_eq!(
        unsafe {
            libc::getsockopt(
                socket.as_raw_fd(),
                libc::SOL_SOCKET,
                libc::SO_PEERCRED,
                std::ptr::addr_of_mut!(peer).cast(),
                &mut size,
            )
        },
        0
    );
    assert_eq!(usize::try_from(size).unwrap(), std::mem::size_of_val(&peer));
    assert!(peer.pid > 1);
    // getppid has no pointers or mutable state.
    assert_eq!(peer.pid, unsafe { libc::getppid() });
    let parent = fs::metadata(format!("/proc/{}/exe", peer.pid)).unwrap();
    let binary = fs::metadata(std::env::current_exe().unwrap()).unwrap();
    assert_eq!((parent.dev(), parent.ino()), (binary.dev(), binary.ino()));
    let root = std::env::current_dir().unwrap();
    assert_eq!(
        root.parent().unwrap(),
        std::env::temp_dir().canonicalize().unwrap()
    );
    assert!(
        root.file_name()
            .unwrap()
            .as_encoded_bytes()
            .starts_with(b".tmp")
    );
    let fixture = fs::symlink_metadata(&root).unwrap();
    assert!(fixture.is_dir());
    assert_eq!(fixture.uid(), peer.uid);
    assert_eq!(fixture.mode() & 0o777, 0o700);
    let profile = fs::symlink_metadata(root.join("com.ejupilabs.kareero")).unwrap();
    assert!(profile.is_dir());
    assert_eq!(profile.uid(), peer.uid);
    assert_eq!(profile.mode() & 0o022, 0);
    bounded(&socket);
    socket
}

fn open(owner: &Entries, caller: &Caller, goal: Uuid, agent: bool) -> Uuid {
    let direct = owner.begin_open().unwrap();
    let accepted = owner.accept_goal(caller, direct, goal).unwrap();
    assert_eq!(accepted.entry.as_deref(), Some(direct.to_string().as_str()));
    if !agent {
        return direct;
    }
    let parent = Uuid::parse_str(
        &owner
            .transition(caller, direct, Move::OpenAgent, check_session)
            .unwrap(),
    )
    .unwrap();
    Uuid::parse_str(
        &owner
            .transition(caller, parent, Move::OpenSearch, |_, _| Err(Unavailable))
            .unwrap(),
    )
    .unwrap()
}

fn tag(status: RetainedRowStatus) -> u8 {
    match status {
        RetainedRowStatus::Saved => 1,
        RetainedRowStatus::SourceKept => 2,
        RetainedRowStatus::Missing => 3,
        other => panic!("unexpected recovery disposition: {other:?}"),
    }
}

fn assert_recovery_excluded(profile: &Path) {
    let directory = fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW)
        .open(profile.join("retained-row-recovery"))
        .unwrap();
    assert!(matches!(
        directory.try_lock(),
        Err(fs::TryLockError::WouldBlock)
    ));
}

fn hit(socket: &mut UnixStream, at: u8) {
    socket.write_all(&[at]).unwrap();
    assert_eq!(receive(socket), CONTINUE);
}

#[test]
#[ignore = "spawned only through the anonymous synthetic recovery control"]
fn recovery_actor() {
    let mut socket = inherited();
    let mode = receive(&mut socket);
    let agent = flag(receive(&mut socket));
    let goal = uuid(&mut socket);
    let caller = Caller {
        window: "main".into(),
        profile: std::env::current_dir()
            .unwrap()
            .join("com.ejupilabs.kareero"),
    };
    let owner = Entries::default();
    let entry = open(&owner, &caller, goal, agent);
    match mode {
        WRITE => {
            let selection = (uuid(&mut socket), uuid(&mut socket));
            let source = flag(receive(&mut socket));
            let view = released(&owner, &caller, entry, selection);
            let row = if source { &view.pending } else { &view.saved };
            socket.write_all(&[IDENTIFIED]).unwrap();
            socket.write_all(row.operation.as_bytes()).unwrap();
            assert_eq!(receive(&mut socket), CONTINUE);
            let mut committed = socket.try_clone().unwrap();
            let result = owner
                .keep_retained_row_with_recovery_barriers(
                    &caller,
                    entry,
                    view.display,
                    row,
                    || hit(&mut socket, PUBLISHED),
                    || hit(&mut committed, COMMITTED),
                )
                .unwrap();
            assert_eq!(tag(result), if source { 2 } else { 1 });
        }
        CHECK => {
            let operation = uuid(&mut socket);
            let expected = receive(&mut socket);
            if expected == 0 {
                // In the writer-first order the published directory must still
                // exclude a second process before native Check attempts to enter.
                assert_recovery_excluded(&caller.profile);
                assert!(
                    owner
                        .check_retained_recovery(&caller, entry, operation)
                        .is_err()
                );
            } else {
                let kind = if flag(receive(&mut socket)) {
                    RetainedRowKind::KeepSource
                } else {
                    RetainedRowKind::SaveMatch
                };
                let original = original_files(&caller.profile);
                for _ in 0..2 {
                    assert!(
                        owner
                            .list_retained_recovery(&caller, entry)
                            .unwrap()
                            .contains(&(operation, kind))
                    );
                    assert_eq!(
                        tag(owner
                            .check_retained_recovery(&caller, entry, operation)
                            .unwrap()),
                        expected
                    );
                    assert_eq!(original_files(&caller.profile), original);
                }
            }
        }
        GUARDED_CHECK => {
            let operation = uuid(&mut socket);
            let expected = receive(&mut socket);
            let outcome = owner
                .check_retained_recovery_with_fixture_barrier(&caller, entry, operation, || {
                    hit(&mut socket, GUARD_HELD)
                })
                .unwrap();
            assert_eq!(tag(outcome), expected);
        }
        GUARDED_ACK => {
            let operation = uuid(&mut socket);
            let expected = receive(&mut socket);
            let (consent, status) = owner
                .review_retained_recovery_ack(&caller, entry, operation)
                .unwrap();
            assert_eq!(tag(status), expected);
            owner
                .ack_retained_recovery_with_fixture_barrier(
                    &caller,
                    entry,
                    operation,
                    consent,
                    || hit(&mut socket, GUARD_HELD),
                )
                .unwrap();
            assert!(
                owner
                    .check_retained_recovery(&caller, entry, operation)
                    .is_err()
            );
        }
        CONTENDING_ACK => {
            let operation = uuid(&mut socket);
            let expected = receive(&mut socket);
            let (consent, status) = owner
                .review_retained_recovery_ack(&caller, entry, operation)
                .unwrap();
            assert_eq!(tag(status), expected);
            hit(&mut socket, ACK_REVIEWED);
            assert_recovery_excluded(&caller.profile);
            let admitted = std::cell::Cell::new(false);
            assert!(
                owner
                    .ack_retained_recovery_with_fixture_barrier(
                        &caller,
                        entry,
                        operation,
                        consent,
                        || admitted.set(true),
                    )
                    .is_err()
            );
            assert!(
                !admitted.get(),
                "acknowledgement never acquired the recovery guard"
            );
            assert_recovery_excluded(&caller.profile);
        }
        _ => panic!("unknown recovery fixture"),
    }
    socket.write_all(&[COMPLETE]).unwrap();
}

fn destination(profile: &Path, source: bool) -> PathBuf {
    profile.join(if source {
        "pending-panta-sources-v2.sqlite3"
    } else {
        "goal-vacancies.sqlite3"
    })
}

fn check_after_restart(f: &Fixture, agent: bool, operation: Uuid, expected: u8, source: bool) {
    let mut reader = Actor::start(f, CHECK, agent);
    reader.send_id(operation);
    reader.send(expected);
    if expected != 0 {
        reader.send(u8::from(source));
    }
    reader.finish();
}

fn check_and_retire_with_provider_absent(
    f: &Fixture,
    agent: bool,
    operation: Uuid,
    expected: u8,
    source: bool,
) {
    let profile = &f.caller.profile;
    let provider = profile.join("swiss-listing-access");
    let parked = f._temp.path().join("forgotten-provider");
    fs::rename(&provider, &parked).unwrap();
    let original_provider = original_files(&parked);
    let absent = || {
        assert!(
            matches!(fs::symlink_metadata(&provider), Err(error) if error.kind() == std::io::ErrorKind::NotFound)
        );
    };
    absent();
    check_after_restart(f, agent, operation, expected, source);
    absent();

    let recovery = profile.join("retained-row-recovery");
    let reference = recovery.join(operation.to_string());
    let original = original_files(profile);
    assert!(reference.is_file());
    let mut acknowledger = Actor::start(f, GUARDED_ACK, !agent);
    acknowledger.send_id(operation);
    acknowledger.send(expected);
    acknowledger.expect(GUARD_HELD);
    absent();
    assert_eq!(original_files(profile), original);
    acknowledger.send(CONTINUE);
    acknowledger.finish();
    absent();
    assert!(!reference.exists());
    let expected: Vec<_> = original
        .into_iter()
        .filter(|(path, _)| path != &reference)
        .collect();
    assert_eq!(original_files(profile), expected);
    assert_eq!(original_files(&parked), original_provider);
}

#[tokio::test]
async fn separate_process_loss_before_and_after_destination_commit_is_recoverable_after_forget() {
    for agent in [false, true] {
        for source in [false, true] {
            for after_commit in [false, true] {
                let f = Fixture::new();
                let page = first_page(&f, agent).await;
                let profile = &f.caller.profile;
                let target = destination(profile, source);
                assert!(!target.exists());

                let mut writer = Actor::start(&f, WRITE, agent);
                writer.send_id(page.selection.0);
                writer.send_id(page.selection.1);
                writer.send(u8::from(source));
                writer.expect(IDENTIFIED);
                let operation = uuid(&mut writer.wire);
                writer.send(CONTINUE);
                writer.expect(PUBLISHED);
                assert!(!target.exists());
                check_after_restart(&f, !agent, operation, 0, source);
                assert!(!target.exists());

                if after_commit {
                    writer.send(CONTINUE);
                    writer.expect(COMMITTED);
                    assert!(target.is_file());
                }
                writer.killed_at_barrier();
                let expected = if !after_commit {
                    3
                } else if source {
                    2
                } else {
                    1
                };
                check_after_restart(&f, !agent, operation, expected, source);

                let shown = released(&page.owner, &f.caller, page.entry, page.selection);
                let removal = page
                    .owner
                    .review_retained_forget(&f.caller, page.entry, shown.display)
                    .unwrap();
                assert_eq!(
                    page.owner
                        .confirm_retained_forget(
                            &f.caller,
                            page.entry,
                            shown.display,
                            removal.reference
                        )
                        .unwrap(),
                    RetainedForgetStatus::Confirmed,
                );

                // Cold Check does not enter retained/provider storage even while
                // another owner excludes that entire directory.
                let provider = fs::OpenOptions::new()
                    .read(true)
                    .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW)
                    .open(profile.join("swiss-listing-access"))
                    .unwrap();
                provider.try_lock().unwrap();
                check_after_restart(&f, agent, operation, expected, source);
                drop(provider);
                check_and_retire_with_provider_absent(&f, agent, operation, expected, source);
                assert_eq!(target.is_file(), after_commit);
                no_more_reads(&page).await;
            }
        }
    }
}

#[tokio::test]
async fn independent_check_or_ack_guard_refuses_a_competing_write_before_publication() {
    for ack in [false, true] {
        for agent in [false, true] {
            let f = Fixture::new();
            let page = first_page(&f, agent).await;
            let shown = released(&page.owner, &f.caller, page.entry, page.selection);
            let (original, competing, expected) = if agent {
                (&shown.pending, &shown.saved, RetainedRowStatus::SourceKept)
            } else {
                (&shown.saved, &shown.pending, RetainedRowStatus::Saved)
            };
            assert_eq!(
                page.owner
                    .keep_retained_row(&f.caller, page.entry, shown.display, original)
                    .unwrap(),
                expected,
            );
            let mut reader =
                Actor::start(&f, if ack { GUARDED_ACK } else { GUARDED_CHECK }, !agent);
            reader.send_id(original.operation);
            reader.send(tag(expected));
            reader.expect(GUARD_HELD);
            let before = original_files(&f.caller.profile);
            assert!(
                page.owner
                    .keep_retained_row(&f.caller, page.entry, shown.display, competing)
                    .is_err()
            );
            assert_eq!(original_files(&f.caller.profile), before);
            reader.send(CONTINUE);
            reader.finish();
            let refs = page
                .owner
                .list_retained_recovery(&f.caller, page.entry)
                .unwrap();
            assert_eq!(
                refs,
                if ack {
                    Vec::new()
                } else {
                    vec![(original.operation, original.kind)]
                }
            );
            assert!(!destination(&f.caller.profile, !agent).exists());
            assert!(
                page.owner
                    .keep_retained_row(&f.caller, page.entry, shown.display, competing)
                    .is_err()
            );
            no_more_reads(&page).await;
        }
    }
}

#[tokio::test]
async fn publication_and_commit_exclude_check_and_an_earlier_reference_acknowledgement() {
    for agent in [false, true] {
        let f = Fixture::new();
        let page = first_page(&f, agent).await;
        let shown = released(&page.owner, &f.caller, page.entry, page.selection);
        let source = agent;
        let (earlier, expected) = if source {
            (&shown.saved, RetainedRowStatus::Saved)
        } else {
            (&shown.pending, RetainedRowStatus::SourceKept)
        };
        assert_eq!(
            page.owner
                .keep_retained_row(&f.caller, page.entry, shown.display, earlier)
                .unwrap(),
            expected
        );
        let acknowledgers = [(); 2].map(|()| {
            let mut reader = Actor::start(&f, CONTENDING_ACK, !agent);
            reader.send_id(earlier.operation);
            reader.send(tag(expected));
            reader.expect(ACK_REVIEWED);
            reader
        });

        let profile = &f.caller.profile;
        let provider = profile.join("swiss-listing-access");
        let debit = original_files(&provider);
        let target = destination(profile, source);
        let mut writer = Actor::start(&f, WRITE, agent);
        writer.send_id(page.selection.0);
        writer.send_id(page.selection.1);
        writer.send(u8::from(source));
        writer.expect(IDENTIFIED);
        let operation = uuid(&mut writer.wire);
        assert_ne!(operation, earlier.operation);

        for (marker, acknowledger) in [PUBLISHED, COMMITTED].into_iter().zip(acknowledgers) {
            writer.send(CONTINUE);
            writer.expect(marker);
            assert_eq!(target.is_file(), marker == COMMITTED);
            let original = original_files(profile);
            check_after_restart(&f, !agent, operation, 0, source);
            // The acknowledgement refers to an earlier, positively checked
            // operation. This proves profile-wide exclusion, not same-row ordering.
            let mut acknowledger = acknowledger;
            acknowledger.send(CONTINUE);
            acknowledger.finish();
            assert_eq!(original_files(profile), original);
        }
        writer.killed_at_barrier();
        check_after_restart(&f, !agent, operation, if source { 2 } else { 1 }, source);
        check_after_restart(&f, agent, earlier.operation, tag(expected), !source);
        assert_eq!(original_files(&provider), debit);
        no_more_reads(&page).await;
    }
}
