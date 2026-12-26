use super::*;
use std::fs::TryLockError;
use std::io::Read;
use std::os::fd::{AsFd, AsRawFd, OwnedFd};
use std::os::unix::net::UnixStream;
use std::process::{Child, Command, Stdio};
use std::time::Instant;

const STEP_TIMEOUT: Duration = Duration::from_secs(8);
const READY: u8 = 1;
const CONFIRM: u8 = 2;
const FINISHED: u8 = 3;

struct ForgetChild {
    child: Child,
    control: UnixStream,
}

impl Drop for ForgetChild {
    fn drop(&mut self) {
        if !matches!(self.child.try_wait(), Ok(Some(_))) {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}

fn bounded_control(socket: &UnixStream) {
    socket.set_read_timeout(Some(STEP_TIMEOUT)).unwrap();
    socket.set_write_timeout(Some(STEP_TIMEOUT)).unwrap();
}

fn expect_signal(socket: &mut UnixStream, expected: u8) {
    let mut signal = [0];
    socket.read_exact(&mut signal).unwrap();
    assert_eq!(signal, [expected]);
}

impl ForgetChild {
    fn review(f: &Fixture, selection: (Uuid, Uuid), agent: bool, expect_commit: bool) -> Self {
        let (control, child_control) = UnixStream::pair().unwrap();
        bounded_control(&control);
        let child = Command::new(std::env::current_exe().unwrap())
            .args([
                "--ignored",
                "--exact",
                concat!(module_path!(), "::forget_actor"),
            ])
            .current_dir(f._temp.path())
            .stdin(Stdio::from(OwnedFd::from(child_control)))
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        let mut actor = Self { child, control };
        for id in [f.first, selection.0, selection.1] {
            actor.control.write_all(id.as_bytes()).unwrap();
        }
        actor
            .control
            .write_all(&[u8::from(agent), u8::from(expect_commit)])
            .unwrap();
        expect_signal(&mut actor.control, READY);
        actor
    }

    fn confirm(mut self) {
        self.control.write_all(&[CONFIRM]).unwrap();
        expect_signal(&mut self.control, FINISHED);
        let deadline = Instant::now() + STEP_TIMEOUT;
        loop {
            if let Some(status) = self.child.try_wait().unwrap() {
                assert!(status.success());
                return;
            }
            assert!(Instant::now() < deadline, "Forget actor did not retire");
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

fn inherited_fixture_socket() -> UnixStream {
    let socket = UnixStream::from(std::io::stdin().as_fd().try_clone_to_owned().unwrap());
    assert!(socket.local_addr().unwrap().is_unnamed());
    assert!(socket.peer_addr().unwrap().is_unnamed());
    let mut peer = libc::ucred {
        pid: 0,
        uid: 0,
        gid: 0,
    };
    let mut size = std::mem::size_of_val(&peer).try_into().unwrap();
    // SAFETY: Linux fills the initialized buffer with the credentials of the process that
    // created this anonymous socket pair. The clone keeps the descriptor live.
    let result = unsafe {
        libc::getsockopt(
            socket.as_raw_fd(),
            libc::SOL_SOCKET,
            libc::SO_PEERCRED,
            (&mut peer as *mut libc::ucred).cast(),
            &mut size,
        )
    };
    assert_eq!(result, 0);
    assert_eq!(usize::try_from(size).unwrap(), std::mem::size_of_val(&peer));
    assert!(peer.pid > 1);
    // SAFETY: getppid has no arguments and returns a process identifier.
    assert_eq!(peer.pid, unsafe { libc::getppid() });
    let parent = fs::metadata(format!("/proc/{}/exe", peer.pid)).unwrap();
    let me = fs::metadata(std::env::current_exe().unwrap()).unwrap();
    assert_eq!((parent.dev(), parent.ino()), (me.dev(), me.ino()));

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
    let root_meta = fs::symlink_metadata(&root).unwrap();
    assert!(root_meta.is_dir());
    assert_eq!(root_meta.uid(), peer.uid);
    assert_eq!(root_meta.mode() & 0o777, 0o700);
    let profile = fs::symlink_metadata(root.join("com.ejupilabs.kareero")).unwrap();
    assert!(profile.is_dir());
    assert_eq!(profile.uid(), peer.uid);
    bounded_control(&socket);
    socket
}

fn read_uuid(socket: &mut UnixStream) -> Uuid {
    let mut bytes = [0; 16];
    socket.read_exact(&mut bytes).unwrap();
    let id = Uuid::from_bytes(bytes);
    assert_eq!(id.get_version_num(), 4);
    id
}

#[test]
#[ignore = "spawned only by the two-process retained row controls"]
fn forget_actor() {
    let mut control = inherited_fixture_socket();
    let goal = read_uuid(&mut control);
    let selection = (read_uuid(&mut control), read_uuid(&mut control));
    let mut flags = [0; 2];
    control.read_exact(&mut flags).unwrap();
    let [agent, expect_commit] = flags.map(|flag| match flag {
        0 => false,
        1 => true,
        _ => panic!("invalid fixture selector"),
    });
    let caller = Caller {
        window: "main".into(),
        profile: std::env::current_dir()
            .unwrap()
            .join("com.ejupilabs.kareero"),
    };
    let owner = Entries::default();
    let direct = owner.begin_open().unwrap();
    let opened = owner.accept_goal(&caller, direct, goal).unwrap();
    assert_eq!(opened.entry.as_deref(), Some(direct.to_string().as_str()));
    assert_eq!(opened.goal.id, goal.to_string());
    let entry = if agent {
        let parent = Uuid::parse_str(
            &owner
                .transition(&caller, direct, Move::OpenAgent, check_session)
                .unwrap(),
        )
        .unwrap();
        Uuid::parse_str(
            &owner
                .transition(&caller, parent, Move::OpenSearch, |_, _| Err(Unavailable))
                .unwrap(),
        )
        .unwrap()
    } else {
        direct
    };
    let view = released(&owner, &caller, entry, selection);
    let reviewed = owner
        .review_retained_forget(&caller, entry, view.display)
        .unwrap();
    let provider_path = caller.profile.join("swiss-listing-access");
    let provider = fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW)
        .open(&provider_path)
        .unwrap();
    let opened_provider = provider.metadata().unwrap();
    let assert_excluded = || {
        let current = fs::symlink_metadata(&provider_path).unwrap();
        assert_eq!(
            (current.dev(), current.ino()),
            (opened_provider.dev(), opened_provider.ino())
        );
        assert!(matches!(provider.try_lock(), Err(TryLockError::WouldBlock)));
    };
    control.write_all(&[READY]).unwrap();
    expect_signal(&mut control, CONFIRM);
    if !expect_commit {
        assert_excluded();
    }
    let result = owner.confirm_retained_forget(&caller, entry, view.display, reviewed.reference);
    if expect_commit {
        assert_eq!(result.unwrap(), RetainedForgetStatus::Confirmed);
        assert!(owner.list(&caller, entry, || ()).unwrap().rows.is_empty());
    } else {
        // A contended exclusive admission fails before any possible change.
        assert!(result.is_err());
        assert_excluded();
    }
    control.write_all(&[FINISHED]).unwrap();
}

#[tokio::test]
async fn confirmed_removal_in_another_process_refuses_both_destination_writes() {
    for agent in [false, true] {
        let f = Fixture::new();
        let page = first_page(&f, agent).await;
        let view = released(&page.owner, &f.caller, page.entry, page.selection);
        ForgetChild::review(&f, page.selection, !agent, true).confirm();
        let removed = original_files(&f.caller.profile);
        for row in [&view.saved, &view.pending] {
            assert!(
                page.owner
                    .keep_retained_row(&f.caller, page.entry, view.display, row)
                    .is_err()
            );
            assert_eq!(
                page.owner
                    .check_retained_row(&f.caller, page.entry, row)
                    .unwrap(),
                RetainedRowStatus::Missing
            );
        }
        assert_eq!(original_files(&f.caller.profile), removed);
        no_more_reads(&page).await;
    }
}

#[tokio::test]
async fn either_destination_excludes_confirmed_removal_until_its_real_write_finishes() {
    for agent in [false, true] {
        for kind in [RetainedRowKind::SaveMatch, RetainedRowKind::KeepSource] {
            let f = Fixture::new();
            let page = first_page(&f, agent).await;
            let view = released(&page.owner, &f.caller, page.entry, page.selection);
            let (row, other, expected) = match kind {
                RetainedRowKind::SaveMatch => {
                    (&view.saved, &view.pending, RetainedRowStatus::Saved)
                }
                RetainedRowKind::KeepSource => {
                    (&view.pending, &view.saved, RetainedRowStatus::SourceKept)
                }
            };
            let provider = f.caller.profile.join("swiss-listing-access");
            let debit = original_files(&provider);
            let before = original_files(&f.caller.profile);
            let child = ForgetChild::review(&f, page.selection, !agent, false);
            assert_eq!(
                page.owner
                    .keep_retained_row_with_fixture_barrier(
                        &f.caller,
                        page.entry,
                        view.display,
                        row,
                        || {
                            child.confirm();
                            assert_eq!(original_files(&f.caller.profile), before);
                        }
                    )
                    .unwrap(),
                expected
            );
            assert_eq!(original_files(&provider), debit);
            ForgetChild::review(&f, page.selection, !agent, true).confirm();
            page.owner.teardown("main");
            let cold = Entries::default();
            let handle = open_first_search(&f, &cold, agent);
            assert!(cold.list(&f.caller, handle, || ()).unwrap().rows.is_empty());
            let removed = original_files(&f.caller.profile);
            for _ in 0..2 {
                assert_eq!(
                    cold.check_retained_row(&f.caller, handle, row).unwrap(),
                    expected
                );
                assert_eq!(
                    cold.check_retained_row(&f.caller, handle, other).unwrap(),
                    RetainedRowStatus::Missing
                );
            }
            assert_eq!(original_files(&f.caller.profile), removed);
            no_more_reads(&page).await;
        }
    }
}
