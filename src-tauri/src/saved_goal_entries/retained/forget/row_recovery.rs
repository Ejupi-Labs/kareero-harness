//! Private recovery references for writes to independent retained destinations.
mod record;
use super::{
    Caller, Entries, Entry, Unavailable, eligible,
    row_actions::{RetainedRowKind, RetainedRowStatus},
};
use crate::{
    pending_source_store::{self, Existing, RecoverySource},
    saved_goal_entries::Route,
    vacancy_store::{VacancyStore, retained_destination::RetainedProfile},
};
pub(super) use record::{Binding, Target};
use record::{SIZE, version_four};
use std::{
    ffi::{CStr, CString},
    fs::{self, File, Metadata, TryLockError},
    io::{self, Read, Write},
    os::{
        fd::{AsRawFd, FromRawFd},
        unix::fs::MetadataExt,
    },
    time::{Duration, Instant},
};
use uuid::Uuid;

const NAME: &CStr = c"retained-row-recovery";
const MAX_RECORDS: usize = 256;
pub(super) type Identity = (u64, u64);

pub(super) struct Recovery<'a> {
    profile: &'a File,
    original: Identity,
    directory: File,
    directory_id: Identity,
}

fn id(metadata: &Metadata) -> Identity {
    (metadata.dev(), metadata.ino())
}

fn directory(file: &File, private: bool) -> Result<Identity, Unavailable> {
    let meta = file.metadata().map_err(|_| Unavailable)?;
    // SAFETY: geteuid has no arguments and returns a user identifier.
    let uid = unsafe { libc::geteuid() };
    let forbidden = if private { 0o077 } else { 0o022 };
    if !meta.is_dir() || meta.uid() != uid || meta.mode() & forbidden != 0 {
        return Err(Unavailable);
    }
    Ok(id(&meta))
}

fn open_at(parent: &File, name: &CStr, flags: i32) -> io::Result<File> {
    // SAFETY: the live directory descriptor and NUL-terminated name are held
    // for the call. A successful descriptor is newly owned.
    let fd = unsafe {
        libc::openat(
            parent.as_raw_fd(),
            name.as_ptr(),
            flags | libc::O_CLOEXEC | libc::O_NOFOLLOW,
            0o600,
        )
    };
    if fd < 0 {
        Err(io::Error::last_os_error())
    } else {
        // SAFETY: openat returned a new descriptor.
        Ok(unsafe { File::from_raw_fd(fd) })
    }
}

fn open_directory(profile: &File) -> io::Result<File> {
    open_at(profile, NAME, libc::O_RDONLY | libc::O_DIRECTORY)
}

fn record_meta(file: &File, links: u64) -> Result<Metadata, Unavailable> {
    let meta = file.metadata().map_err(|_| Unavailable)?;
    // SAFETY: geteuid has no arguments and returns a user identifier.
    let uid = unsafe { libc::geteuid() };
    if !meta.is_file() || meta.nlink() != links || meta.uid() != uid || meta.mode() & 0o777 != 0o600
    {
        return Err(Unavailable);
    }
    Ok(meta)
}

fn change_stamp(meta: &Metadata) -> (i64, i64, i64, i64) {
    (
        meta.ctime(),
        meta.ctime_nsec(),
        meta.mtime(),
        meta.mtime_nsec(),
    )
}

struct PinnedRecord {
    file: File,
    original: Metadata,
    directory: Identity,
    binding: Binding,
}

pub(in super::super) struct RecoveryAcknowledgement {
    consent: Uuid,
    record: PinnedRecord,
    status: RetainedRowStatus,
}

impl PinnedRecord {
    fn check(&self, current: &PinnedRecord) -> Result<(), Unavailable> {
        let held = record_meta(&self.file, 1)?;
        if id(&held) != id(&self.original)
            || id(&held) != id(&current.original)
            || change_stamp(&held) != change_stamp(&self.original)
            || change_stamp(&held) != change_stamp(&current.original)
            || self.directory != current.directory
            || self.binding != current.binding
        {
            return Err(Unavailable);
        }
        Ok(())
    }
}

impl<'a> Recovery<'a> {
    pub(super) fn open(profile: &'a File, create: bool) -> Result<Option<Self>, Unavailable> {
        let original = directory(profile, false)?;
        let held = match open_directory(profile) {
            Ok(held) => held,
            Err(error) if error.kind() == io::ErrorKind::NotFound && create => {
                // SAFETY: the qualified directory descriptor and constant name are live.
                let made = unsafe { libc::mkdirat(profile.as_raw_fd(), NAME.as_ptr(), 0o700) };
                if made != 0 && io::Error::last_os_error().kind() != io::ErrorKind::AlreadyExists {
                    return Err(Unavailable);
                }
                open_directory(profile).map_err(|_| Unavailable)?
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(_) => return Err(Unavailable),
        };
        let directory_id = directory(&held, true)?;
        let deadline = Instant::now() + Duration::from_millis(500);
        loop {
            let remaining = deadline
                .checked_duration_since(Instant::now())
                .ok_or(Unavailable)?;
            match held.try_lock() {
                Ok(()) if Instant::now() < deadline => break,
                Err(TryLockError::WouldBlock) => {
                    std::thread::sleep(remaining.min(Duration::from_millis(5)))
                }
                _ => return Err(Unavailable),
            }
        }
        let guard = Self {
            profile,
            original,
            directory: held,
            directory_id,
        };
        guard.recheck()?;
        Ok(Some(guard))
    }

    pub(super) fn recheck(&self) -> Result<(), Unavailable> {
        let current = open_directory(self.profile).map_err(|_| Unavailable)?;
        if directory(self.profile, false)? != self.original
            || directory(&self.directory, true)? != self.directory_id
            || directory(&current, true)? != self.directory_id
        {
            return Err(Unavailable);
        }
        Ok(())
    }

    fn read_record(&self, operation: Uuid) -> Result<Binding, Unavailable> {
        Ok(self.pin_record(operation)?.binding)
    }

    fn pin_record(&self, operation: Uuid) -> Result<PinnedRecord, Unavailable> {
        let name = CString::new(operation.to_string()).map_err(|_| Unavailable)?;
        let open = || {
            open_at(&self.directory, &name, libc::O_RDONLY | libc::O_NONBLOCK)
                .map_err(|_| Unavailable)
        };
        let mut file = open()?;
        let original = record_meta(&file, 1)?;
        if original.len() != SIZE as u64 {
            return Err(Unavailable);
        }
        let mut bytes = [0; SIZE];
        file.read_exact(&mut bytes).map_err(|_| Unavailable)?;
        let after = record_meta(&open()?, 1)?;
        if id(&original) != id(&after)
            || after.len() != original.len()
            || change_stamp(&original) != change_stamp(&after)
        {
            return Err(Unavailable);
        }
        let binding = Binding::decode(
            &bytes,
            self.original,
            self.directory_id,
            id(&original),
            operation,
        )?;
        Ok(PinnedRecord {
            file,
            original,
            directory: self.directory_id,
            binding,
        })
    }

    fn retire(&self, pinned: &PinnedRecord) -> Result<(), Unavailable> {
        self.recheck()?;
        let current = self.pin_record(pinned.binding.operation)?;
        pinned.check(&current)?;
        let name = CString::new(pinned.binding.operation.to_string()).map_err(|_| Unavailable)?;
        // SAFETY: the qualified directory is locked and the name is the exact
        // canonical entry checked against the still-held original file.
        if unsafe { libc::unlinkat(self.directory.as_raw_fd(), name.as_ptr(), 0) } != 0 {
            return Err(Unavailable);
        }
        record_meta(&pinned.file, 0)?;
        self.directory.sync_all().map_err(|_| Unavailable)?;
        if !matches!(
            open_at(&self.directory, &name, libc::O_RDONLY | libc::O_NONBLOCK),
            Err(error) if error.kind() == io::ErrorKind::NotFound
        ) {
            return Err(Unavailable);
        }
        self.recheck()
    }

    pub(super) fn inventory(&self) -> Result<Vec<Binding>, Unavailable> {
        self.recheck()?;
        let before = self.directory.metadata().map_err(|_| Unavailable)?;
        let mut records = Vec::new();
        // This kernel path addresses the held directory, including across a rename.
        for entry in fs::read_dir(format!("/proc/self/fd/{}", self.directory.as_raw_fd()))
            .map_err(|_| Unavailable)?
        {
            if records.len() == MAX_RECORDS {
                return Err(Unavailable);
            }
            let name = entry.map_err(|_| Unavailable)?.file_name();
            let name = name.to_str().ok_or(Unavailable)?;
            let operation = Uuid::parse_str(name).map_err(|_| Unavailable)?;
            if !version_four(operation) || operation.to_string() != name {
                return Err(Unavailable);
            }
            records.push(self.read_record(operation)?);
        }
        let after = self.directory.metadata().map_err(|_| Unavailable)?;
        self.recheck()?;
        if change_stamp(&before) != change_stamp(&after) {
            return Err(Unavailable);
        }
        records.sort_unstable_by_key(|binding| binding.operation);
        if records
            .windows(2)
            .any(|pair| pair[0].operation == pair[1].operation)
        {
            return Err(Unavailable);
        }
        Ok(records)
    }

    pub(super) fn publish(&self, binding: &Binding) -> Result<(), Unavailable> {
        self.publish_with_directory_sync(binding, File::sync_all)
    }

    fn publish_with_directory_sync(
        &self,
        binding: &Binding,
        sync: impl FnOnce(&File) -> io::Result<()>,
    ) -> Result<(), Unavailable> {
        if binding.profile != self.original {
            return Err(Unavailable);
        }
        let records = self.inventory()?;
        if records.len() == MAX_RECORDS
            || records.iter().any(|row| row.operation == binding.operation)
        {
            return Err(Unavailable);
        }
        // An unpublished inode cannot occupy a slot after interruption or be
        // mistaken for a reference. Unsupported filesystems refuse the effect.
        let mut stage = open_at(&self.directory, c".", libc::O_TMPFILE | libc::O_RDWR)
            .map_err(|_| Unavailable)?;
        let original = id(&record_meta(&stage, 0)?);
        let bytes = binding.encode(self.directory_id, original)?;
        stage
            .write_all(&bytes)
            .and_then(|()| stage.sync_all())
            .map_err(|_| Unavailable)?;
        self.recheck()?;
        let source = CString::new(format!("/proc/self/fd/{}", stage.as_raw_fd()))
            .map_err(|_| Unavailable)?;
        let name = CString::new(binding.operation.to_string()).map_err(|_| Unavailable)?;
        // SAFETY: the stage and directory descriptors remain live and both
        // paths are NUL-terminated. linkat fails if the destination exists.
        let published = unsafe {
            libc::linkat(
                libc::AT_FDCWD,
                source.as_ptr(),
                self.directory.as_raw_fd(),
                name.as_ptr(),
                libc::AT_SYMLINK_FOLLOW,
            )
        };
        if published != 0 {
            return Err(Unavailable);
        }
        stage.sync_all().map_err(|_| Unavailable)?;
        sync(&self.directory).map_err(|_| Unavailable)?;
        // Another process may have created the directory before its durability
        // was resolved. Qualify the parent link before any independent effect.
        open_at(self.profile, c".", libc::O_RDONLY | libc::O_DIRECTORY)
            .and_then(|parent| parent.sync_all())
            .map_err(|_| Unavailable)?;
        self.verify(binding)
    }

    pub(super) fn verify(&self, binding: &Binding) -> Result<(), Unavailable> {
        self.recheck()?;
        if self.read_record(binding.operation)? != *binding {
            return Err(Unavailable);
        }
        self.recheck()
    }
}

fn with_current_goal<T>(
    entry: &Entry,
    action: impl FnOnce(
        Option<&Recovery<'_>>,
        &dyn Fn() -> Result<(), Unavailable>,
    ) -> Result<T, Unavailable>,
) -> Result<T, Unavailable> {
    entry.goal.read_with_file_check(
        || true,
        |saved, check_goal| {
            if saved != entry.opened {
                return Err(Unavailable);
            }
            if matches!(entry.route, Route::AgentSearch { .. }) {
                crate::goal_agent::original_person_session(&entry.caller.profile, &saved.id)
                    .map_err(|_| Unavailable)?;
            }
            check_goal()?;
            let recovery = Recovery::open(entry.goal.profile_descriptor(), false)?;
            let result = action(recovery.as_ref(), check_goal)?;
            if let Some(recovery) = &recovery {
                recovery.recheck()?;
            }
            check_goal()?;
            Ok(result)
        },
    )
}

impl Binding {
    fn with_status<T>(
        &self,
        entry: &Entry,
        decide: impl FnOnce(RetainedRowStatus) -> Result<T, Unavailable>,
    ) -> Result<T, Unavailable> {
        if self.goal != entry.goal.id || self.profile != entry.goal.profile_identity()? {
            return Err(Unavailable);
        }
        let profile = &entry.caller.profile;
        let goal = self.goal.to_string();
        match &self.target {
            Target::Match(id) => VacancyStore::new(profile)
                .with_retained_vacancy_id(self.profile, &goal, id, |saved| {
                    decide(if saved {
                        RetainedRowStatus::Saved
                    } else {
                        RetainedRowStatus::Missing
                    })
                    .map_err(|_| crate::vacancies::VacancyError::store())
                })
                .map_err(|_| Unavailable),
            Target::Source {
                collection,
                consent,
                row,
                tuple,
            } => pending_source_store::with_retained_source_id(
                RetainedProfile {
                    root: profile,
                    original: self.profile,
                },
                RecoverySource {
                    goal: &goal,
                    read: &format!("panta-retained-first:{collection}:{consent}"),
                    operation: &self.operation.to_string(),
                    row,
                    tuple,
                },
                |outcome| {
                    decide(match outcome {
                        Existing::Active(_) => RetainedRowStatus::SourceKept,
                        Existing::Removed => RetainedRowStatus::SourceRemoved,
                        Existing::Rejected => RetainedRowStatus::SourceAlreadyKept,
                        Existing::Missing => RetainedRowStatus::Missing,
                    })
                    .map_err(|_| crate::vacancies::VacancyError::store())
                },
            )
            .map_err(|_| Unavailable),
        }
    }

    fn kind(&self) -> RetainedRowKind {
        match self.target {
            Target::Match(_) => RetainedRowKind::SaveMatch,
            Target::Source { .. } => RetainedRowKind::KeepSource,
        }
    }
}

impl Entries {
    pub(crate) fn review_retained_recovery_ack(
        &self,
        caller: &Caller,
        handle: Uuid,
        operation: Uuid,
    ) -> Result<(Uuid, RetainedRowStatus), Unavailable> {
        self.review_retained_recovery_ack_with(caller, handle, operation, || Ok(()))
    }

    pub(crate) fn review_retained_recovery_ack_with(
        &self,
        caller: &Caller,
        handle: Uuid,
        operation: Uuid,
        returning: impl FnOnce() -> Result<(), Unavailable>,
    ) -> Result<(Uuid, RetainedRowStatus), Unavailable> {
        let mut state = self.0.lock().map_err(|_| Unavailable)?;
        let entry = eligible(&state, caller, handle)?;
        let proposal = with_current_goal(&entry, |recovery, check_goal| {
            let recovery = recovery.ok_or(Unavailable)?;
            let record = recovery.goal_record(entry.goal.id, operation)?;
            returning()?;
            check_goal()?;
            let status = record.binding.with_status(&entry, |status| {
                record.check(&recovery.pin_record(operation)?)?;
                check_goal()?;
                Ok(status)
            })?;
            Ok(RecoveryAcknowledgement {
                consent: Uuid::new_v4(),
                record,
                status,
            })
        })?;
        let result = (proposal.consent, proposal.status);
        state.retained.recovery_ack = Some(proposal);
        Ok(result)
    }

    pub(crate) fn ack_retained_recovery(
        &self,
        caller: &Caller,
        handle: Uuid,
        operation: Uuid,
        consent: Uuid,
    ) -> Result<(), Unavailable> {
        self.ack_retained_recovery_with(caller, handle, operation, consent, || Ok(()), || ())
    }

    #[cfg(test)]
    pub(crate) fn ack_retained_recovery_with_fixture_barrier(
        &self,
        caller: &Caller,
        handle: Uuid,
        operation: Uuid,
        consent: Uuid,
        after_recovery_guard: impl FnOnce(),
    ) -> Result<(), Unavailable> {
        self.ack_retained_recovery_with(
            caller,
            handle,
            operation,
            consent,
            || Ok(()),
            after_recovery_guard,
        )
    }

    pub(crate) fn ack_retained_recovery_with(
        &self,
        caller: &Caller,
        handle: Uuid,
        operation: Uuid,
        consent: Uuid,
        returning: impl FnOnce() -> Result<(), Unavailable>,
        after_recovery_guard: impl FnOnce(),
    ) -> Result<(), Unavailable> {
        let mut state = self.0.lock().map_err(|_| Unavailable)?;
        let entry = eligible(&state, caller, handle)?;
        let pending = &mut state.retained.recovery_ack;
        require_ack(pending.as_ref(), entry.goal.id, operation, consent)?;
        let proposal = pending.take().ok_or(Unavailable)?;
        with_current_goal(&entry, |recovery, check_goal| {
            let recovery = recovery.ok_or(Unavailable)?;
            let original = recovery.goal_record(entry.goal.id, operation)?;
            proposal.record.check(&original)?;
            after_recovery_guard();
            returning()?;
            check_goal()?;
            original.binding.with_status(&entry, |status| {
                if status != proposal.status {
                    return Err(Unavailable);
                }
                check_goal()?;
                recovery.retire(&proposal.record)
            })
        })
    }

    pub(crate) fn cancel_retained_recovery_ack(
        &self,
        caller: &Caller,
        handle: Uuid,
        operation: Uuid,
        consent: Uuid,
    ) -> Result<(), Unavailable> {
        self.cancel_retained_recovery_ack_with(caller, handle, operation, consent, || Ok(()))
    }

    pub(crate) fn cancel_retained_recovery_ack_with(
        &self,
        caller: &Caller,
        handle: Uuid,
        operation: Uuid,
        consent: Uuid,
        returning: impl FnOnce() -> Result<(), Unavailable>,
    ) -> Result<(), Unavailable> {
        let mut state = self.0.lock().map_err(|_| Unavailable)?;
        let entry = eligible(&state, caller, handle)?;
        let pending = &mut state.retained.recovery_ack;
        require_ack(pending.as_ref(), entry.goal.id, operation, consent)?;
        with_current_goal(&entry, |_, _| returning())?;
        *pending = None;
        Ok(())
    }

    pub(crate) fn list_retained_recovery(
        &self,
        caller: &Caller,
        handle: Uuid,
    ) -> Result<Vec<(Uuid, RetainedRowKind)>, Unavailable> {
        self.list_retained_recovery_with(caller, handle, || Ok(()))
    }

    pub(crate) fn list_retained_recovery_with(
        &self,
        caller: &Caller,
        handle: Uuid,
        returning: impl FnOnce() -> Result<(), Unavailable>,
    ) -> Result<Vec<(Uuid, RetainedRowKind)>, Unavailable> {
        let state = self.0.lock().map_err(|_| Unavailable)?;
        let entry = eligible(&state, caller, handle)?;
        with_current_goal(&entry, |recovery, _| {
            let rows = if let Some(recovery) = recovery {
                recovery
                    .inventory()?
                    .into_iter()
                    .filter(|binding| binding.goal == entry.goal.id)
                    .map(|binding| (binding.operation, binding.kind()))
                    .collect()
            } else {
                Vec::new()
            };
            returning()?;
            Ok(rows)
        })
    }

    pub(crate) fn check_retained_recovery(
        &self,
        caller: &Caller,
        handle: Uuid,
        operation: Uuid,
    ) -> Result<RetainedRowStatus, Unavailable> {
        self.check_retained_recovery_with(caller, handle, operation, || Ok(()), || ())
    }

    #[cfg(test)]
    pub(crate) fn check_retained_recovery_with_fixture_barrier(
        &self,
        caller: &Caller,
        handle: Uuid,
        operation: Uuid,
        after_recovery_guard: impl FnOnce(),
    ) -> Result<RetainedRowStatus, Unavailable> {
        self.check_retained_recovery_with(
            caller,
            handle,
            operation,
            || Ok(()),
            after_recovery_guard,
        )
    }

    pub(crate) fn check_retained_recovery_with(
        &self,
        caller: &Caller,
        handle: Uuid,
        operation: Uuid,
        returning: impl FnOnce() -> Result<(), Unavailable>,
        after_recovery_guard: impl FnOnce(),
    ) -> Result<RetainedRowStatus, Unavailable> {
        let state = self.0.lock().map_err(|_| Unavailable)?;
        let entry = eligible(&state, caller, handle)?;
        with_current_goal(&entry, |recovery, check_goal| {
            let recovery = recovery.ok_or(Unavailable)?;
            let record = recovery.goal_record(entry.goal.id, operation)?;
            after_recovery_guard();
            returning()?;
            check_goal()?;
            record.binding.with_status(&entry, |status| {
                record.check(&recovery.pin_record(operation)?)?;
                check_goal()?;
                Ok(status)
            })
        })
    }
}

impl Recovery<'_> {
    fn goal_record(&self, goal: Uuid, operation: Uuid) -> Result<PinnedRecord, Unavailable> {
        let binding = self
            .inventory()?
            .into_iter()
            .find(|binding| binding.operation == operation && binding.goal == goal)
            .ok_or(Unavailable)?;
        let pinned = self.pin_record(operation)?;
        if pinned.binding != binding {
            return Err(Unavailable);
        }
        Ok(pinned)
    }
}

fn require_ack(
    pending: Option<&RecoveryAcknowledgement>,
    goal: Uuid,
    operation: Uuid,
    consent: Uuid,
) -> Result<(), Unavailable> {
    pending
        .filter(|pending| {
            pending.consent == consent
                && pending.record.binding.operation == operation
                && pending.record.binding.goal == goal
        })
        .map(|_| ())
        .ok_or(Unavailable)
}

#[cfg(test)]
mod tests;
