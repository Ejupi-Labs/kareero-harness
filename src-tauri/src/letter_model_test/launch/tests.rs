//! Exercise the real two-way byte protocol without a display, runtime, model,
//! command invocation, listener, host service or user directory.
use super::*;
use std::{cell::RefCell, os::unix::net::UnixDatagram};

fn next_second() -> Instant {
    Instant::now() + Duration::from_secs(1)
}

fn observed(values: &[Status]) -> (Result<Status>, Vec<Status>) {
    let (a, b) = UnixStream::pair().unwrap();
    for &value in values {
        write_word(&b, value).unwrap();
    }
    b.shutdown(Shutdown::Write).unwrap();
    let seen = RefCell::new(Vec::new());
    let result = receive(&a, next_second(), &|phase| {
        if let Some(value) = phase {
            seen.borrow_mut().push(value)
        }
        true
    });
    (result, seen.into_inner())
}

#[test]
fn the_controller_needs_a_connected_unix_stream() {
    let (socket, peer) = UnixStream::pair().unwrap();
    let input = OwnedFd::from(socket);
    assert_eq!(stream(&input), Ok(()));
    assert_eq!(
        stream(&UnixDatagram::unbound().unwrap().into()),
        Err(Status::Isolation)
    );
    assert_eq!(
        stream(&fs::File::open("/dev/null").unwrap().into()),
        Err(Status::Isolation)
    );
    assert!(!closed(&peer));
    drop(input);
    assert!(closed(&peer));
}

#[test]
fn a_positive_private_acknowledgement_is_required_before_any_handoff() {
    for bytes in [&[PRIVATE_READY][..], &[0], &[PRIVATE_READY, 0], &[255]] {
        let (a, mut b) = UnixStream::pair().unwrap();
        b.write_all(bytes).unwrap();
        let reply = ready(&a, next_second(), || false);
        if bytes == [PRIVATE_READY] {
            assert_eq!(reply, Ok(()))
        } else {
            assert_eq!(reply, Err(Status::Isolation))
        }
    }
    let (a, b) = UnixStream::pair().unwrap();
    assert_eq!(ready(&a, next_second(), || true), Err(Status::Cancelled));
    assert_eq!(ready(&a, Instant::now(), || false), Err(Status::Timeout));
    drop(b);
    assert_eq!(ready(&a, next_second(), || false), Err(Status::Isolation));
}

#[test]
fn two_supervisors_must_agree_on_an_ordered_read_and_stop() {
    use Status::*;
    let phases = [Loading, Verifying, Stopping];
    let (result, trace) = observed(&[Loading, Verifying, Stopping, Passed]);
    assert_eq!(result, Ok(Passed));
    assert_eq!(trace, phases);
    for values in [
        &[Passed][..],
        &[Loading, Passed],
        &[Stopping, Passed],
        &[Loading, Stopping, Passed],
        &[Loading, Verifying, Passed],
        &[Verifying, Stopping, Passed],
        &[Loading, Loading],
        &[Loading, Verifying, Verifying],
        &[Loading, Stopping, Verifying],
        &[Stopping, Stopping],
        &[Loading, Verifying, Stopping],
        &[Loading, Unconfirmed],
        &[],
    ] {
        assert_eq!(observed(values).0, Err(Unconfirmed));
    }
    assert_eq!(observed(&[Missing]).0, Ok(Missing));
    assert_eq!(observed(&[Loading, Stopping, Startup]).0, Ok(Startup));
    assert_eq!(
        observed(&[Loading, Verifying, Stopping, Incompatible]).0,
        Ok(Incompatible)
    );
}

#[test]
fn a_closed_or_invalid_private_reply_never_claims_retirement() {
    let (a, mut b) = UnixStream::pair().unwrap();
    b.write_all(&[PRIVATE_READY]).unwrap();
    assert_eq!(
        receive(&a, next_second(), &|_| true),
        Err(Status::Unconfirmed)
    );
    assert_eq!(write_word(&b, Status::Checking), Err(Status::Isolation));
    b.shutdown(Shutdown::Write).unwrap();
    assert_eq!(
        receive(&a, next_second(), &|_| false),
        Err(Status::Unconfirmed)
    );
    assert!(closed(&b));
}

#[test]
fn a_cancelled_or_expired_visit_cannot_publish_late_success() {
    use Status::*;
    for (expired, status) in [(true, Timeout), (false, Cancelled)] {
        let (a, b) = UnixStream::pair().unwrap();
        for phase in [Loading, Verifying, Stopping, Passed] {
            write_word(&b, phase).unwrap()
        }
        let deadline = if expired {
            Instant::now()
        } else {
            next_second()
        };
        let result = receive(&a, deadline, &|value| value != Some(Verifying));
        assert_eq!(result, Ok(status));
        assert!(closed(&b));
    }
}

#[test]
fn server_uses_only_the_fixed_profile_and_environment() {
    let files = install::Installation {
        model: fs::File::open("/dev/null").unwrap(),
        runtime: vec![],
    };
    let cmd = private::server(&files);
    assert_eq!(cmd.get_program(), "/runtime/llama-server");
    assert_eq!(cmd.get_current_dir(), Some(Path::new("/runtime")));
    assert!(
        cmd.get_args()
            .eq(super::super::SERVER_ARGS.iter().map(std::ffi::OsStr::new))
    );
    let env: Vec<_> = cmd
        .get_envs()
        .map(|(key, value)| (key.to_str().unwrap(), value.unwrap().to_str().unwrap()))
        .collect();
    assert_eq!(
        env,
        [
            ("HOME", "/tmp"),
            ("LANG", "C"),
            ("LD_LIBRARY_PATH", "/runtime")
        ]
    );
}
