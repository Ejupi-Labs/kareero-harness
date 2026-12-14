//! Guard the first application bytes, including when a parked driver wakes later.

use crate::{
    gmail::MailCustodyWitness,
    gmail_handoff::{HandoffClock, HandoffRefusal, OriginalCutoff},
};
use hyper::rt::{Read, ReadBufCursor, Write};
use std::{
    cell::Cell,
    io,
    pin::Pin,
    sync::{Arc, Mutex},
    task::{Context, Poll},
};

#[derive(Clone)]
pub(super) struct WriteBoundary(Arc<Mutex<State>>);

enum State {
    Parked,
    Armed(OriginalCutoff),
    Accepted(HandoffClock),
    Refused(HandoffRefusal),
    Possible,
}

#[derive(Clone, Copy)]
struct ScopedWitness {
    boundary: *const Mutex<State>,
    borrowed_check: *const (),
}

thread_local! {
    static ACTIVE_WITNESS: Cell<Option<ScopedWitness>> = const { Cell::new(None) };
}

struct RestoreWitness(Option<ScopedWitness>);

impl Drop for RestoreWitness {
    fn drop(&mut self) {
        ACTIVE_WITNESS.with(|cell| cell.set(self.0));
    }
}

#[derive(Clone, Copy)]
pub(super) enum WriteObservation {
    Unstarted,
    Accepted(HandoffClock),
    Refused(HandoffRefusal),
    Possible,
}

impl WriteBoundary {
    pub(super) fn new() -> Self {
        Self(Arc::new(Mutex::new(State::Parked)))
    }

    fn arm(&self, cutoff: OriginalCutoff) -> Result<(), HandoffRefusal> {
        let mut state = self
            .0
            .lock()
            .map_err(|_| HandoffRefusal::AuthorityUnproved)?;
        if !matches!(*state, State::Parked) {
            return Err(HandoffRefusal::AlreadyDecided);
        }
        *state = State::Armed(cutoff);
        Ok(())
    }

    pub(super) fn poll_with_witness<T>(
        &self,
        cutoff: OriginalCutoff,
        verify: &MailCustodyWitness<'_>,
        poll: impl FnOnce() -> T,
    ) -> Result<T, HandoffRefusal> {
        self.arm(cutoff)?;
        let borrowed = &verify;
        let witness = ScopedWitness {
            boundary: Arc::as_ptr(&self.0),
            borrowed_check: std::ptr::from_ref(borrowed).cast::<()>(),
        };
        let _restore = RestoreWitness(ACTIVE_WITNESS.with(|cell| cell.replace(Some(witness))));
        Ok(poll())
    }

    fn verify(&self) -> Result<(), HandoffRefusal> {
        let witness = ACTIVE_WITNESS
            .with(Cell::get)
            .filter(|witness| witness.boundary == Arc::as_ptr(&self.0))
            .ok_or(HandoffRefusal::AuthorityUnproved)?;
        // The pointer addresses the reference in poll_with_witness. Its TLS
        // entry exists only for that synchronous call, on this thread, and
        // RestoreWitness clears it on every exit, including unwinding.
        let verify = unsafe { &*witness.borrowed_check.cast::<&MailCustodyWitness<'_>>() };
        verify()
    }

    fn accepted(&self) -> bool {
        self.0
            .lock()
            .is_ok_and(|state| matches!(*state, State::Accepted(_)))
    }

    pub(super) fn observe_and_disarm(&self) -> WriteObservation {
        let Ok(mut state) = self.0.lock() else {
            return WriteObservation::Possible;
        };
        match *state {
            State::Parked => WriteObservation::Unstarted,
            State::Armed(_) => {
                *state = State::Parked;
                WriteObservation::Unstarted
            }
            State::Accepted(at) => WriteObservation::Accepted(at),
            State::Refused(refusal) => WriteObservation::Refused(refusal),
            State::Possible => WriteObservation::Possible,
        }
    }
}

pub(super) struct GuardedIo<T> {
    stream: T,
    boundary: WriteBoundary,
}

impl<T> GuardedIo<T> {
    pub(super) fn new(stream: T, boundary: WriteBoundary) -> Self {
        Self { stream, boundary }
    }
}

impl<T: Read + Unpin> Read for GuardedIo<T> {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buffer: ReadBufCursor<'_>,
    ) -> Poll<io::Result<()>> {
        Pin::new(&mut self.stream).poll_read(cx, buffer)
    }
}

fn admission_error() -> io::Error {
    io::Error::other("Original mail transport admission is unavailable")
}

impl<T: Write + Unpin> Write for GuardedIo<T> {
    fn poll_write(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buffer: &[u8],
    ) -> Poll<io::Result<usize>> {
        let this = self.get_mut();
        if buffer.is_empty() {
            return Poll::Ready(Ok(0));
        }
        let Ok(mut state) = this.boundary.0.lock() else {
            return Poll::Ready(Err(admission_error()));
        };
        match &*state {
            State::Accepted(_) => return Pin::new(&mut this.stream).poll_write(cx, buffer),
            State::Armed(cutoff) => {
                if let Err(refusal) = this.boundary.verify() {
                    *state = State::Refused(refusal);
                    return Poll::Ready(Err(admission_error()));
                }
                if let Err(refusal) = cutoff.availability(HandoffClock::sample()) {
                    *state = State::Refused(refusal);
                    return Poll::Ready(Err(admission_error()));
                }
                // Native TLS can make progress before reporting Pending or an
                // error. From this point, only a joined positive write is
                // affirmative acceptance. Every other outcome is uncertain.
                let outcome = Pin::new(&mut this.stream).poll_write(cx, buffer);
                let custody = this.boundary.verify();
                let after = HandoffClock::sample();
                if matches!(outcome, Poll::Ready(Ok(count)) if count > 0)
                    && custody.is_ok()
                    && cutoff.availability(after).is_ok()
                {
                    *state = State::Accepted(after);
                    return outcome;
                }
                *state = State::Possible;
            }
            State::Parked => *state = State::Refused(HandoffRefusal::AuthorityUnproved),
            State::Refused(_) | State::Possible => (),
        }
        Poll::Ready(Err(admission_error()))
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        if self.boundary.accepted() {
            Pin::new(&mut self.stream).poll_flush(cx)
        } else {
            Poll::Ready(Ok(()))
        }
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        if self.boundary.accepted() {
            Pin::new(&mut self.stream).poll_shutdown(cx)
        } else {
            Poll::Ready(Ok(()))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        task::Waker,
        time::{Duration, SystemTime},
    };

    struct ObservedWrite<'a>(&'a Cell<usize>);

    impl Write for ObservedWrite<'_> {
        fn poll_write(
            self: Pin<&mut Self>,
            _: &mut Context<'_>,
            bytes: &[u8],
        ) -> Poll<io::Result<usize>> {
            self.0.set(self.0.get() + 1);
            Poll::Ready(Ok(bytes.len()))
        }

        fn poll_flush(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<io::Result<()>> {
            Poll::Ready(Ok(()))
        }

        fn poll_shutdown(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<io::Result<()>> {
            Poll::Ready(Ok(()))
        }
    }

    #[test]
    fn loss_of_the_live_witness_blocks_first_write_or_preserves_a_possible_release() {
        for (proved_before, expected_writes) in [(false, 0), (true, 1)] {
            let writes = Cell::new(0);
            let boundary = WriteBoundary::new();
            let mut io = GuardedIo::new(ObservedWrite(&writes), boundary.clone());
            let cutoff = crate::gmail_handoff::MailHandoff::new(
                uuid::Uuid::new_v4(),
                Some(SystemTime::now() + Duration::from_secs(2)),
                HandoffClock::sample(),
            )
            .for_release()
            .unwrap();
            let witness = || {
                (proved_before && writes.get() == 0)
                    .then_some(())
                    .ok_or(HandoffRefusal::AuthorityUnproved)
            };
            let result = boundary
                .poll_with_witness(cutoff, &witness, || {
                    Pin::new(&mut io).poll_write(&mut Context::from_waker(Waker::noop()), b"mail")
                })
                .unwrap();
            assert!(matches!(result, Poll::Ready(Err(_))));
            assert_eq!(writes.get(), expected_writes);
            assert_eq!(boundary.verify(), Err(HandoffRefusal::AuthorityUnproved));
            match (proved_before, boundary.observe_and_disarm()) {
                (false, WriteObservation::Refused(HandoffRefusal::AuthorityUnproved))
                | (true, WriteObservation::Possible) => (),
                _ => panic!("the witness must distinguish refusal from uncertain release"),
            }
        }
    }
}
