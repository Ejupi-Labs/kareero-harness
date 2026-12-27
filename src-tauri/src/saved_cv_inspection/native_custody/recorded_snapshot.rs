//! Non-replacing first snapshot publication under the witnessed inspection child.
use super::super::super::bound_publication::{Completion, LaunchClaim};
use super::*;
use crate::saved_cv_inspection::contract::{sha256, valid_hash};

pub(in crate::saved_cv_inspection::native_custody) const WITNESS: &CStr =
    c"saved-cv-inspection-admission";
pub(in crate::saved_cv_inspection::native_custody) const SNAPSHOT: &CStr =
    c"saved-cv-inspection.json";
pub(super) const TEMPORARY: &CStr = c"saved-cv-inspection-first.tmp";
pub(super) const LAUNCH_WITNESS: &CStr = c"saved-cv-inspection-launch";

#[derive(Clone, Copy, Eq, PartialEq)]
pub(super) enum LaunchEvents {
    Absent,
    Created,
    Written,
    Ready,
}

impl LaunchEvents {
    pub(super) fn observe(&mut self, mask: u32, cookie: u32) -> bool {
        if cookie != 0 {
            return false;
        }
        *self = match (*self, mask) {
            (Self::Absent, libc::IN_CREATE) => Self::Created,
            (Self::Created, libc::IN_MODIFY) => Self::Written,
            (Self::Written, libc::IN_CLOSE_WRITE) => Self::Ready,
            _ => return false,
        };
        true
    }
}

fn launch_witness_bytes(id: Uuid, completion: &str, configuration: &str) -> Result<Vec<u8>> {
    require(v4(id) && valid_hash(completion) && valid_hash(configuration))?;
    Ok(format!("{id}\n{completion}\n{configuration}\n").into_bytes())
}

pub(super) fn write_launch_witness(
    directory: &File,
    id: Uuid,
    completion: &str,
    configuration: &str,
    intact: &dyn Fn() -> bool,
) -> Result<ObjectWitness> {
    require_absent(directory, LAUNCH_WITNESS)?;
    let bytes = launch_witness_bytes(id, completion, configuration)?;
    let witness = create(directory, LAUNCH_WITNESS, &bytes, intact)?;
    require(intact())?;
    directory.sync_all().checked()?;
    check_file(directory, LAUNCH_WITNESS, &witness, &bytes)?;
    require(intact())?;
    Ok(witness)
}

pub(super) fn check_launch_witness(
    directory: &File,
    claim: &LaunchClaim<ObjectWitness>,
    observe: &dyn Fn(&File) -> bool,
) -> Result<()> {
    let bytes = launch_witness_bytes(claim.id, &claim.completion_digest, &claim.configuration)?;
    check_file_observed(directory, LAUNCH_WITNESS, &claim.witness, &bytes, observe)
}

const MAX_FIRST_SNAPSHOT: usize = 64 * 1024;

#[derive(Clone, Copy, Eq, PartialEq)]
pub(super) enum Events {
    Empty,
    WitnessCreated,
    WitnessWritten,
    WitnessReady,
    TemporaryCreated,
    TemporaryWritten,
    TemporaryReady,
    Moving(u32),
    Published,
}

impl Events {
    pub(super) fn observe(&mut self, mask: u32, cookie: u32, name: &[u8]) -> bool {
        use Events::*;
        *self = match (*self, name, mask, cookie) {
            (Empty, name, libc::IN_CREATE, 0) if name == WITNESS.to_bytes() => WitnessCreated,
            (WitnessCreated | WitnessWritten, name, libc::IN_MODIFY, 0)
                if name == WITNESS.to_bytes() =>
            {
                WitnessWritten
            }
            (WitnessWritten, name, libc::IN_CLOSE_WRITE, 0) if name == WITNESS.to_bytes() => {
                WitnessReady
            }
            (WitnessReady, name, libc::IN_CREATE, 0) if name == TEMPORARY.to_bytes() => {
                TemporaryCreated
            }
            (TemporaryCreated | TemporaryWritten, name, libc::IN_MODIFY, 0)
                if name == TEMPORARY.to_bytes() =>
            {
                TemporaryWritten
            }
            (TemporaryWritten, name, libc::IN_CLOSE_WRITE, 0) if name == TEMPORARY.to_bytes() => {
                TemporaryReady
            }
            (TemporaryReady, name, libc::IN_MOVED_FROM, cookie)
                if cookie != 0 && name == TEMPORARY.to_bytes() =>
            {
                Moving(cookie)
            }
            (Moving(from), name, libc::IN_MOVED_TO, cookie)
                if cookie == from && name == SNAPSHOT.to_bytes() =>
            {
                Published
            }
            _ => return false,
        };
        true
    }

    pub(super) fn witness_present(self) -> bool {
        self != Self::Empty
    }

    pub(super) fn temporary_present(self) -> bool {
        matches!(
            self,
            Self::TemporaryCreated | Self::TemporaryWritten | Self::TemporaryReady
        )
    }
}

fn watched<T>(
    directory: &File,
    initial: Events,
    finished: Events,
    action: impl FnOnce() -> Result<T>,
) -> Result<T> {
    let watch = Watch::new(directory)?;
    let result = action();
    let mut phase = initial;
    let events = watch.drain(|mask, cookie, leaf| phase.observe(mask, cookie, leaf));
    let closed = watch.close();
    let value = result?;
    events?;
    closed?;
    require(phase == finished)?;
    Ok(value)
}

fn create(
    directory: &File,
    name: &CStr,
    bytes: &[u8],
    current: &dyn Fn() -> bool,
) -> Result<ObjectWitness> {
    require(current())?;
    let file = open_at(directory, name, libc::O_RDWR | libc::O_CREAT | libc::O_EXCL).checked()?;
    with_file(file, |mut file| {
        let witness = original(file, false)?;
        named(directory, name, &witness, false)?;
        require(current())?;
        file.write_all(bytes).checked()?;
        file.sync_all().checked()?;
        Ok(witness)
    })
}

fn check_file_observed(
    directory: &File,
    name: &CStr,
    expected: &ObjectWitness,
    bytes: &[u8],
    observe: &dyn Fn(&File) -> bool,
) -> Result<()> {
    with_file(
        open_at(directory, name, libc::O_RDONLY).checked()?,
        |file| {
            require(
                original(file, false)? == *expected
                    && observe(file)
                    && file.metadata().checked()?.len() == bytes.len() as u64,
            )?;
            let mut read = vec![0; bytes.len() + 1];
            let count = file.read_at(&mut read, 0).checked()?;
            require(count == bytes.len() && &read[..count] == bytes)?;
            named(directory, name, expected, false)
        },
    )
}

fn check_file(directory: &File, name: &CStr, expected: &ObjectWitness, bytes: &[u8]) -> Result<()> {
    check_file_observed(directory, name, expected, bytes, &|_| true)
}

pub(in crate::saved_cv_inspection::native_custody) fn write_store_witness(
    directory: &File,
    nonce: Uuid,
    current: &dyn Fn() -> bool,
) -> Result<ObjectWitness> {
    require(v4(nonce))?;
    require_absent(directory, SNAPSHOT)?;
    require_absent(directory, TEMPORARY)?;
    watched(directory, Events::Empty, Events::WitnessReady, || {
        let witness = create(directory, WITNESS, nonce.as_bytes(), current)?;
        require(current())?;
        directory.sync_all().checked()?;
        check_file(directory, WITNESS, &witness, nonce.as_bytes())?;
        require(current())?;
        Ok(witness)
    })
}

pub(in crate::saved_cv_inspection::native_custody) fn publish_first_snapshot(
    directory: &File,
    witness: &ObjectWitness,
    nonce: Uuid,
    reservation_digest: &str,
    bytes: &[u8],
    current: &dyn Fn() -> bool,
) -> Result<Completion<ObjectWitness>> {
    require(
        v4(nonce)
            && valid_hash(reservation_digest)
            && !bytes.is_empty()
            && bytes.len() <= MAX_FIRST_SNAPSHOT,
    )?;
    check_file(directory, WITNESS, witness, nonce.as_bytes())?;
    require_absent(directory, SNAPSHOT)?;
    watched(directory, Events::WitnessReady, Events::Published, || {
        let snapshot = create(directory, TEMPORARY, bytes, current)?;
        require(current())?;
        named(directory, TEMPORARY, &snapshot, false)?;
        let fd = directory.as_raw_fd();
        require(
            unsafe {
                libc::renameat2(
                    fd,
                    TEMPORARY.as_ptr(),
                    fd,
                    SNAPSHOT.as_ptr(),
                    libc::RENAME_NOREPLACE,
                )
            } == 0,
        )?;
        require(current())?;
        directory.sync_all().checked()?;
        let proof = Completion {
            witness: witness.clone(),
            snapshot,
            reservation_digest: reservation_digest.into(),
            snapshot_digest: sha256(bytes),
        };
        check_first_snapshot(directory, &proof, nonce, reservation_digest, bytes)?;
        require(current())?;
        Ok(proof)
    })
}

pub(in crate::saved_cv_inspection::native_custody) fn check_first_snapshot(
    directory: &File,
    proof: &Completion<ObjectWitness>,
    nonce: Uuid,
    reservation_digest: &str,
    bytes: &[u8],
) -> Result<()> {
    check_first_snapshot_observed(directory, proof, nonce, reservation_digest, bytes, &|_| {
        true
    })
}

pub(super) fn check_first_snapshot_observed(
    directory: &File,
    proof: &Completion<ObjectWitness>,
    nonce: Uuid,
    reservation_digest: &str,
    bytes: &[u8],
    observe: &dyn Fn(&File) -> bool,
) -> Result<()> {
    require(
        v4(nonce)
            && valid_hash(reservation_digest)
            && !bytes.is_empty()
            && bytes.len() <= MAX_FIRST_SNAPSHOT
            && proof.reservation_digest == reservation_digest
            && proof.snapshot_digest == sha256(bytes)
            && proof.witness != proof.snapshot,
    )?;
    require_absent(directory, TEMPORARY)?;
    check_file_observed(
        directory,
        WITNESS,
        &proof.witness,
        nonce.as_bytes(),
        observe,
    )?;
    check_file_observed(directory, SNAPSHOT, &proof.snapshot, bytes, observe)?;
    named(directory, WITNESS, &proof.witness, false)?;
    named(directory, SNAPSHOT, &proof.snapshot, false)
}

#[cfg(test)]
mod launch_tests {
    use super::*;
    use crate::applicant_enrollment_bootstrap::linux::anchor::workspace_birth::ordinary::require_disposable_publication_account;

    #[test]
    fn launch_witness_events_require_the_original_exclusive_write_and_close() {
        let mut events = LaunchEvents::Absent;
        assert!(!events.observe(libc::IN_MODIFY, 0));
        assert!(!events.observe(libc::IN_CREATE, 1));
        assert!(events.observe(libc::IN_CREATE, 0));
        assert!(!events.observe(libc::IN_CREATE, 0));
        assert!(!events.observe(libc::IN_CLOSE_WRITE, 0));
        assert!(events.observe(libc::IN_MODIFY, 0));
        assert!(!events.observe(libc::IN_MOVED_TO, 7));
        assert!(events.observe(libc::IN_CLOSE_WRITE, 0));
        assert!(events == LaunchEvents::Ready);
        assert!(!events.observe(libc::IN_MODIFY, 0));
        assert!(!events.observe(libc::IN_DELETE, 0));
    }

    #[test]
    #[ignore = "Requires the independently admitted disposable Linux account and physical filesystem handles"]
    fn launch_witness_refuses_a_second_writer_and_an_identical_substitute() {
        require_disposable_publication_account().unwrap();
        let workspace = tempfile::tempdir().unwrap();
        let directory = File::open(workspace.path()).unwrap();
        let waiting = workspace.path().join(LAUNCH_WITNESS.to_str().unwrap());
        let retired = workspace.path().join("retired-original");
        let id = Uuid::new_v4();
        let completion = "a".repeat(64);
        let configuration = "b".repeat(64);
        let witness =
            write_launch_witness(&directory, id, &completion, &configuration, &|| true).unwrap();
        let original = LaunchClaim {
            id,
            completion_digest: completion,
            configuration,
            witness,
        };
        let check = |claim| check_launch_witness(&directory, claim, &|_| true);
        let bytes = fs::read(&waiting).unwrap();
        assert!(check(&original).is_ok());
        assert!(
            write_launch_witness(
                &directory,
                Uuid::new_v4(),
                &original.completion_digest,
                &original.configuration,
                &|| true,
            )
            .is_err()
        );
        assert_eq!(fs::read(&waiting).unwrap(), bytes);
        assert!(
            check(&LaunchClaim {
                id: Uuid::new_v4(),
                ..original.clone()
            })
            .is_err()
        );

        fs::rename(&waiting, &retired).unwrap();
        assert!(check(&original).is_err());
        fs::copy(&retired, &waiting).unwrap();
        assert_eq!(fs::read(&waiting).unwrap(), bytes);
        assert!(check(&original).is_err());
        fs::remove_file(&waiting).unwrap();
        fs::rename(retired, &waiting).unwrap();
        assert!(check(&original).is_ok());
        fs::write(&waiting, vec![b'x'; bytes.len()]).unwrap();
        assert!(check(&original).is_err());
    }
}
