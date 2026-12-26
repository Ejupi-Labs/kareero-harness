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
        Binding::decode(
            &bytes,
            self.original,
            self.directory_id,
            id(&original),
            operation,
        )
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
    action: impl FnOnce(Option<&Recovery<'_>>) -> Result<T, Unavailable>,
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
            let result = action(recovery.as_ref())?;
            if let Some(recovery) = recovery {
                recovery.recheck()?;
            }
            check_goal()?;
            Ok(result)
        },
    )
}

impl Binding {
    fn check(&self, entry: &Entry) -> Result<RetainedRowStatus, Unavailable> {
        if self.goal != entry.goal.id || self.profile != entry.goal.profile_identity()? {
            return Err(Unavailable);
        }
        let profile = &entry.caller.profile;
        let goal = self.goal.to_string();
        match &self.target {
            Target::Match(id) => {
                let saved = VacancyStore::new(profile)
                    .check_retained_vacancy_id(self.profile, &goal, id)
                    .map_err(|_| Unavailable)?;
                Ok(if saved {
                    RetainedRowStatus::Saved
                } else {
                    RetainedRowStatus::Missing
                })
            }
            Target::Source {
                collection,
                consent,
                row,
                tuple,
            } => {
                let outcome = pending_source_store::check_retained_source_id(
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
                )
                .map_err(|_| Unavailable)?;
                Ok(match outcome {
                    Existing::Active(_) => RetainedRowStatus::SourceKept,
                    Existing::Removed => RetainedRowStatus::SourceRemoved,
                    Existing::Rejected => RetainedRowStatus::SourceAlreadyKept,
                    Existing::Missing => RetainedRowStatus::Missing,
                })
            }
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
    #[cfg(test)]
    pub(crate) fn review_retained_recovery_ack(
        &self,
        _: &Caller,
        _: Uuid,
        _: Uuid,
    ) -> Result<(Uuid, RetainedRowStatus), Unavailable> {
        Err(Unavailable)
    }

    #[cfg(test)]
    pub(crate) fn ack_retained_recovery(
        &self,
        _: &Caller,
        _: Uuid,
        _: Uuid,
        _: Uuid,
    ) -> Result<(), Unavailable> {
        Err(Unavailable)
    }

    pub(crate) fn list_retained_recovery(
        &self,
        caller: &Caller,
        handle: Uuid,
    ) -> Result<Vec<(Uuid, RetainedRowKind)>, Unavailable> {
        let state = self.0.lock().map_err(|_| Unavailable)?;
        let entry = eligible(&state, caller, handle)?;
        with_current_goal(&entry, |recovery| {
            let Some(recovery) = recovery else {
                return Ok(Vec::new());
            };
            Ok(recovery
                .inventory()?
                .into_iter()
                .filter(|binding| binding.goal == entry.goal.id)
                .map(|binding| (binding.operation, binding.kind()))
                .collect())
        })
    }

    pub(crate) fn check_retained_recovery(
        &self,
        caller: &Caller,
        handle: Uuid,
        operation: Uuid,
    ) -> Result<RetainedRowStatus, Unavailable> {
        let state = self.0.lock().map_err(|_| Unavailable)?;
        let entry = eligible(&state, caller, handle)?;
        with_current_goal(&entry, |recovery| {
            let recovery = recovery.ok_or(Unavailable)?;
            let binding = recovery
                .inventory()?
                .into_iter()
                .find(|binding| binding.operation == operation && binding.goal == entry.goal.id)
                .ok_or(Unavailable)?;
            let outcome = binding.check(&entry)?;
            recovery.verify(&binding)?;
            Ok(outcome)
        })
    }
}

#[cfg(test)]
mod tests;
