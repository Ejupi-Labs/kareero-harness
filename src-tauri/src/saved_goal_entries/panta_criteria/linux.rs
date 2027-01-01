use super::CriteriaError;
use crate::{
    goals::{Goal, validate_id},
    recorded_object::RecordedObject,
    saved_goal_entries::{Caller, Entries, Entry, OriginalGoal, Route, Unavailable},
    vacancies::Geography,
};
use panta_source::ReviewedBrief;
use serde::{
    Deserialize, Deserializer, Serialize,
    de::{Error, MapAccess, Visitor, value::MapAccessDeserializer},
};
use serde_json::Value;
use std::{
    ffi::{CStr, CString},
    fmt,
    fs::{File, Metadata, OpenOptions},
    io::{self, Read, Seek, SeekFrom, Write},
    marker::PhantomData,
    os::{
        fd::{AsRawFd, FromRawFd},
        unix::fs::{MetadataExt, OpenOptionsExt},
    },
    sync::Arc,
    time::{Duration, Instant},
};
use uuid::Uuid;

const INITIAL: &str = "initial";
const RECORD_VERSION: u8 = 1;
const MAX_RECORD_BYTES: u64 = 4096;

impl From<Unavailable> for CriteriaError {
    fn from(_: Unavailable) -> Self {
        Self::Unavailable
    }
}

fn nullable<'de, D: Deserializer<'de>, T: Deserialize<'de>>(d: D) -> Result<Option<T>, D::Error> {
    Option::<T>::deserialize(d)
}

/// Derived struct deserialization also accepts positional arrays. Every
/// structured value in this contract is a keyed JSON object. Forward map keys
/// directly to the derived visitor to retain its missing and duplicate checks.
struct Object<T>(T);

impl<'de, T: Deserialize<'de>> Deserialize<'de> for Object<T> {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct ObjectVisitor<T>(PhantomData<T>);
        impl<'de, T: Deserialize<'de>> Visitor<'de> for ObjectVisitor<T> {
            type Value = Object<T>;

            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("a keyed object")
            }

            fn visit_map<A: MapAccess<'de>>(self, map: A) -> Result<Object<T>, A::Error> {
                T::deserialize(MapAccessDeserializer::new(map)).map(Object)
            }
        }
        d.deserialize_map(ObjectVisitor(PhantomData))
    }
}

fn object<'de, D: Deserializer<'de>, T: Deserialize<'de>>(d: D) -> Result<T, D::Error> {
    Object::<T>::deserialize(d).map(|object| object.0)
}

fn nullable_object<'de, D: Deserializer<'de>, T: Deserialize<'de>>(
    d: D,
) -> Result<Option<T>, D::Error> {
    Option::<Object<T>>::deserialize(d).map(|field| field.map(|object| object.0))
}

fn nullable_location<'de, D: Deserializer<'de>>(d: D) -> Result<Option<Geography>, D::Error> {
    match Option::<String>::deserialize(d)?.as_deref() {
        None => Ok(None),
        Some("physical_ch") => Ok(Some(Geography::PhysicalCh)),
        Some("remote_ch_eligible") => Ok(Some(Geography::RemoteChEligible)),
        Some("multi_country_ch") => Ok(Some(Geography::MultiCountryCh)),
        Some(_) => Err(D::Error::custom("invalid location")),
    }
}

fn uuid(value: &str) -> Result<Uuid, CriteriaError> {
    validate_id(value).map_err(|_| CriteriaError::Validation)?;
    Uuid::parse_str(value).map_err(|_| CriteriaError::Validation)
}

fn valid_revision(value: &str) -> bool {
    value == INITIAL || uuid(value).is_ok()
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Criteria {
    terms: String,
    #[serde(deserialize_with = "nullable")]
    canton: Option<String>,
    #[serde(deserialize_with = "nullable_location")]
    location: Option<Geography>,
    internship_only: bool,
}

impl Criteria {
    fn validate(&self) -> Result<(), CriteriaError> {
        // The current provider review removes outer ASCII spaces. The saved setting
        // must agree with the reviewed representation before it can be written.
        if self.terms.trim_matches(' ') != self.terms {
            return Err(CriteriaError::Validation);
        }
        ReviewedBrief::new(
            &self.terms,
            self.canton.as_deref(),
            self.location.map(Into::into),
            self.internship_only,
        )
        .map_err(|_| CriteriaError::Validation)?;
        Ok(())
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ReadInput {
    entry: String,
    goal_id: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ChangeInput {
    entry: String,
    goal_id: String,
    expected_revision: String,
    request_id: String,
    #[serde(deserialize_with = "nullable_object")]
    criteria: Option<Criteria>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Snapshot {
    goal_id: String,
    revision: String,
    #[serde(deserialize_with = "nullable")]
    request_id: Option<String>,
    #[serde(deserialize_with = "nullable_object")]
    criteria: Option<Criteria>,
}

impl Snapshot {
    fn empty(goal: &Goal) -> Self {
        Self {
            goal_id: goal.id.clone(),
            revision: INITIAL.into(),
            request_id: None,
            criteria: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ProfileIdentity {
    device: u64,
    inode: u64,
}

impl ProfileIdentity {
    fn from_metadata(metadata: &Metadata) -> Self {
        Self {
            device: metadata.dev(),
            inode: metadata.ino(),
        }
    }
}

impl RecordedObject for ProfileIdentity {
    fn is_same_object(&self, other: &Self) -> bool {
        (self.device, self.inode).is_same_object(&(other.device, other.inode))
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Record {
    version: u8,
    #[serde(deserialize_with = "object")]
    profile: ProfileIdentity,
    goal_created_at: String,
    base_revision: String,
    #[serde(deserialize_with = "object")]
    snapshot: Snapshot,
}

/// The one field read from a record before the rest of its shape is trusted.
#[derive(Deserialize)]
struct Written {
    version: u64,
}

impl Record {
    fn parse(bytes: &[u8]) -> Result<Self, CriteriaError> {
        if serde_json::from_slice::<Object<Written>>(bytes)
            .is_ok_and(|Object(written)| written.version > u64::from(RECORD_VERSION))
        {
            return Err(CriteriaError::Later);
        }
        serde_json::from_slice::<Object<Self>>(bytes)
            .map(|object| object.0)
            .map_err(|_| CriteriaError::Unreadable)
    }

    /// Everything but the folder. A record in order here which names another
    /// folder came with a copy of the profile.
    fn validate(&self, goal: &Goal) -> Result<(), CriteriaError> {
        let snapshot = &self.snapshot;
        if self.version != RECORD_VERSION
            || self.goal_created_at != goal.created_at
            || snapshot.goal_id != goal.id
            || uuid(&snapshot.revision).is_err()
            || !valid_revision(&self.base_revision)
            || self.base_revision == snapshot.revision
            || snapshot
                .request_id
                .as_deref()
                .is_none_or(|value| uuid(value).is_err())
            || (snapshot.criteria.is_none() && self.base_revision == INITIAL)
            || snapshot
                .criteria
                .as_ref()
                .is_some_and(|values| values.validate().is_err())
        {
            return Err(CriteriaError::Unreadable);
        }
        Ok(())
    }
}

struct RecordFile {
    file: File,
    bytes: Vec<u8>,
    identity: Metadata,
    record: Record,
    /// The record names another profile folder, so its values are not used.
    copied: bool,
}

fn same_inode(left: &Metadata, right: &Metadata) -> bool {
    left.dev() == right.dev() && left.ino() == right.ino()
}

fn private_regular(metadata: &Metadata) -> bool {
    metadata.is_file()
        && metadata.nlink() == 1
        && metadata.uid() == unsafe { libc::geteuid() }
        && metadata.mode() & 0o7777 == 0o600
}

fn same_state(left: &Metadata, right: &Metadata) -> bool {
    same_inode(left, right)
        && private_regular(left)
        && private_regular(right)
        && left.len() == right.len()
        && left.mtime() == right.mtime()
        && left.mtime_nsec() == right.mtime_nsec()
        && left.ctime() == right.ctime()
        && left.ctime_nsec() == right.ctime_nsec()
}

fn unavailable(_: io::Error) -> CriteriaError {
    CriteriaError::Unavailable
}

/// The original profile directory is itself the stable lock object. In a read no
/// lock file, setting, directory or provider store is created. Every operation
/// uses a fresh descriptor and the existing owner still validates the profile and goal.
struct Directory {
    file: File,
    profile: ProfileIdentity,
    name: CString,
    staging: CString,
}

impl Directory {
    fn lock(entry: &Entry, write: bool) -> Result<Self, CriteriaError> {
        let file = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC)
            .open(&entry.caller.profile)
            .map_err(unavailable)?;
        entry.goal.matches_profile(&file)?;
        let mode = if write { libc::LOCK_EX } else { libc::LOCK_SH };
        // Bound time spent waiting on another local process's record activity.
        let deadline = Instant::now() + Duration::from_secs(2);
        loop {
            // SAFETY: this live directory descriptor belongs to this operation.
            if unsafe { libc::flock(file.as_raw_fd(), mode | libc::LOCK_NB) } == 0 {
                break;
            }
            let error = io::Error::last_os_error();
            if !matches!(
                error.kind(),
                io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted
            ) || Instant::now() >= deadline
            {
                return Err(CriteriaError::Unavailable);
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        let profile = ProfileIdentity::from_metadata(&file.metadata().map_err(unavailable)?);
        Ok(Self {
            file,
            profile,
            name: CString::new(format!("panta-search-criteria-{}.json", entry.goal.id))
                .map_err(|_| CriteriaError::Unavailable)?,
            staging: CString::new(format!(".panta-search-criteria-{}.pending", entry.goal.id))
                .map_err(|_| CriteriaError::Unavailable)?,
        })
    }

    fn open(&self, name: &CStr, flags: i32) -> io::Result<File> {
        // SAFETY: both the original directory descriptor and the NUL-terminated
        // generated basename remain valid for the call.
        let fd = unsafe {
            libc::openat(
                self.file.as_raw_fd(),
                name.as_ptr(),
                flags | libc::O_NOFOLLOW | libc::O_CLOEXEC,
                0o600,
            )
        };
        if fd < 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: successful openat transfers a new owned fd.
        Ok(unsafe { File::from_raw_fd(fd) })
    }

    fn read_record(&self, goal: &Goal) -> Result<Option<RecordFile>, CriteriaError> {
        let marker = match self.open(&self.name, libc::O_PATH) {
            Ok(file) => file,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(_) => return Err(CriteriaError::Unavailable),
        };
        let observed = marker.metadata().map_err(unavailable)?;
        if !private_regular(&observed) || observed.len() > MAX_RECORD_BYTES {
            return Err(CriteriaError::Unreadable);
        }
        let file = self
            .open(
                &self.name,
                libc::O_RDONLY | libc::O_NONBLOCK | libc::O_NOATIME,
            )
            .map_err(unavailable)?;
        let before = file.metadata().map_err(unavailable)?;
        if !same_state(&observed, &before) {
            return Err(CriteriaError::Unavailable);
        }
        let mut bytes = Vec::new();
        (&file)
            .take(MAX_RECORD_BYTES + 1)
            .read_to_end(&mut bytes)
            .map_err(unavailable)?;
        let after = file.metadata().map_err(unavailable)?;
        let named = self
            .open(&self.name, libc::O_PATH)
            .map_err(unavailable)?
            .metadata()
            .map_err(unavailable)?;
        if bytes.len() as u64 != before.len()
            || !same_state(&before, &after)
            || !same_state(&after, &named)
        {
            return Err(CriteriaError::Unavailable);
        }
        let record = Record::parse(&bytes)?;
        record.validate(goal)?;
        Ok(Some(RecordFile {
            file,
            copied: !record.profile.is_same_object(&self.profile),
            record,
            bytes,
            identity: after,
        }))
    }

    fn verify_record(
        &self,
        goal: &Goal,
        previous: Option<&RecordFile>,
    ) -> Result<Option<RecordFile>, CriteriaError> {
        let current = self.read_record(goal)?;
        match (previous, current.as_ref()) {
            (None, None) => (),
            (Some(old), Some(new))
                if old.bytes == new.bytes && same_state(&old.identity, &new.identity) => {}
            _ => return Err(CriteriaError::Unavailable),
        }
        Ok(current)
    }

    fn unlink_staging(&self, original: &File) -> Result<(), CriteriaError> {
        let named = self
            .open(&self.staging, libc::O_PATH)
            .map_err(unavailable)?;
        let identity = original.metadata().map_err(unavailable)?;
        if !same_state(&identity, &named.metadata().map_err(unavailable)?) {
            return Err(CriteriaError::Unavailable);
        }
        // SAFETY: the name and descriptor are held; this is only our single staging leaf.
        if unsafe { libc::unlinkat(self.file.as_raw_fd(), self.staging.as_ptr(), 0) } != 0 {
            return Err(CriteriaError::Unavailable);
        }
        Ok(())
    }

    fn abandon_staging(&self) -> Result<(), CriteriaError> {
        match self.open(&self.staging, libc::O_PATH) {
            Ok(original) => {
                // A crash before publication may leave one partial candidate. Never
                // interpret it as a committed setting or remove an unexpected object.
                let metadata = original.metadata().map_err(unavailable)?;
                if !private_regular(&metadata) || metadata.len() > MAX_RECORD_BYTES {
                    return Err(CriteriaError::Unavailable);
                }
                self.unlink_staging(&original)?;
                self.file.sync_all().map_err(unavailable)
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
            Err(_) => Err(CriteriaError::Unavailable),
        }
    }

    fn publish(
        &self,
        goal: &Goal,
        previous: Option<&RecordFile>,
        record: &Record,
        verify_goal: &dyn Fn() -> Result<(), Unavailable>,
    ) -> Result<RecordFile, CriteriaError> {
        self.abandon_staging()?;
        let bytes = serde_json::to_vec(record).map_err(|_| CriteriaError::Unavailable)?;
        if bytes.len() as u64 > MAX_RECORD_BYTES {
            return Err(CriteriaError::Unavailable);
        }
        let mut stage = self
            .open(&self.staging, libc::O_RDWR | libc::O_CREAT | libc::O_EXCL)
            .map_err(unavailable)?;
        let attempt = (|| {
            if !private_regular(&stage.metadata().map_err(unavailable)?) {
                return Err(CriteriaError::Unavailable);
            }
            stage.write_all(&bytes).map_err(unavailable)?;
            stage.sync_all().map_err(unavailable)?;
            let staged_identity = stage.metadata().map_err(unavailable)?;
            stage.seek(SeekFrom::Start(0)).map_err(unavailable)?;
            let mut observed = Vec::new();
            (&stage)
                .take(MAX_RECORD_BYTES + 1)
                .read_to_end(&mut observed)
                .map_err(unavailable)?;
            if observed != bytes {
                return Err(CriteriaError::Unavailable);
            }
            self.verify_record(goal, previous)?;
            let named = self
                .open(&self.staging, libc::O_PATH)
                .map_err(unavailable)?
                .metadata()
                .map_err(unavailable)?;
            if !same_state(&staged_identity, &named) {
                return Err(CriteriaError::Unavailable);
            }
            verify_goal()?;
            // All cooperating writers have the same directory lock. Initial creation
            // also uses kernel no-replace semantics, preventing a surprise overwrite.
            let flags = if previous.is_none() {
                libc::RENAME_NOREPLACE
            } else {
                0
            };
            // SAFETY: both relative basenames and the original directory descriptor remain live.
            if unsafe {
                libc::renameat2(
                    self.file.as_raw_fd(),
                    self.staging.as_ptr(),
                    self.file.as_raw_fd(),
                    self.name.as_ptr(),
                    flags,
                )
            } != 0
            {
                return Err(if self.verify_record(goal, previous).is_ok() {
                    CriteriaError::Unavailable
                } else {
                    CriteriaError::Unknown
                });
            }
            Ok(())
        })();
        if let Err(error) = attempt {
            let _ = self.unlink_staging(&stage);
            return Err(error);
        }
        // The replacement has occurred. Any storage error after this point leaves
        // the outcome unconfirmed, recoverable through a fresh read of the setting.
        self.file.sync_all().map_err(|_| CriteriaError::Unknown)?;
        let readback = self
            .read_record(goal)
            .map_err(|_| CriteriaError::Unknown)?
            .ok_or(CriteriaError::Unknown)?;
        if readback.bytes != bytes
            || !same_state(
                &stage.metadata().map_err(|_| CriteriaError::Unknown)?,
                &readback.identity,
            )
        {
            return Err(CriteriaError::Unknown);
        }
        verify_goal()?;
        Ok(readback)
    }
}

pub(crate) struct Receipt {
    entry: Uuid,
    goal: Arc<OriginalGoal>,
    pub(crate) snapshot: Snapshot,
    /// Values of a copied record, sent only for the person to read.
    copied: Option<Criteria>,
    record: Option<RecordFile>,
}

#[derive(Serialize)]
struct Reply<'a> {
    #[serde(flatten)]
    snapshot: &'a Snapshot,
    #[serde(rename = "copiedCriteria", skip_serializing_if = "Option::is_none")]
    copied: Option<&'a Criteria>,
}

impl Receipt {
    fn new(handle: Uuid, entry: &Entry, saved: &Goal, record: Option<RecordFile>) -> Self {
        let mut snapshot = record
            .as_ref()
            .map(|value| value.record.snapshot.clone())
            .unwrap_or_else(|| Snapshot::empty(saved));
        let copied = if record.as_ref().is_some_and(|value| value.copied) {
            snapshot.criteria.take()
        } else {
            None
        };
        Self {
            entry: handle,
            goal: Arc::clone(&entry.goal),
            snapshot,
            copied,
            record,
        }
    }
}

fn matches_entry(entry: &Entry, goal: Uuid) -> Result<(), Unavailable> {
    if entry.goal.id == goal && matches!(entry.route, Route::Direct | Route::AgentSearch { .. }) {
        Ok(())
    } else {
        Err(Unavailable)
    }
}

impl Entries {
    /// Acquire directory ordering before the in-process entry lock. Then keep the
    /// original goal read transaction and entry live throughout the storage operation.
    fn criteria_operation<T>(
        &self,
        caller: &Caller,
        handle: Uuid,
        goal: Uuid,
        write: bool,
        action: impl FnOnce(
            &Entry,
            Goal,
            &Directory,
            &dyn Fn() -> Result<(), Unavailable>,
        ) -> Result<T, CriteriaError>,
    ) -> Result<T, CriteriaError> {
        let original = self.get(caller, handle)?;
        matches_entry(&original, goal)?;
        let directory = Directory::lock(&original, write)?;
        self.with_locked_entry(caller, handle, |entry| {
            matches_entry(entry, goal)?;
            if !Arc::ptr_eq(&original.goal, &entry.goal) {
                return Err(Unavailable);
            }
            entry.goal.matches_profile(&directory.file)?;
            entry.goal.read_with_file_check(
                || true,
                |saved, check| {
                    if saved != entry.opened {
                        return Err(Unavailable);
                    }
                    check()?;
                    let result = action(entry, saved, &directory, check);
                    // The original goal reader checks the namespace again before it closes.
                    Ok(result)
                },
            )
        })?
    }

    pub(crate) fn read_criteria(
        &self,
        caller: &Caller,
        input: Value,
    ) -> Result<Receipt, CriteriaError> {
        let Object(input): Object<ReadInput> =
            serde_json::from_value(input).map_err(|_| CriteriaError::Unavailable)?;
        let handle = uuid(&input.entry).map_err(|_| CriteriaError::Unavailable)?;
        let goal = uuid(&input.goal_id).map_err(|_| CriteriaError::Unavailable)?;
        self.criteria_operation(caller, handle, goal, false, |entry, saved, directory, _| {
            let record = directory.read_record(&saved)?;
            // An uncertain change can be checked without repeating it. Sync the
            // authoritative record and directory before confirming the observed state.
            if let Some(record) = &record {
                record.file.sync_all().map_err(unavailable)?;
            }
            directory.file.sync_all().map_err(unavailable)?;
            directory.verify_record(&saved, record.as_ref())?;
            Ok(Receipt::new(handle, entry, &saved, record))
        })
    }

    pub(crate) fn change_criteria(
        &self,
        caller: &Caller,
        input: Value,
    ) -> Result<Receipt, CriteriaError> {
        let Object(input): Object<ChangeInput> =
            serde_json::from_value(input).map_err(|_| CriteriaError::Validation)?;
        let handle = uuid(&input.entry)?;
        let goal = uuid(&input.goal_id)?;
        uuid(&input.request_id)?;
        if !valid_revision(&input.expected_revision) {
            return Err(CriteriaError::Validation);
        }
        if let Some(criteria) = &input.criteria {
            criteria.validate()?;
        }
        self.criteria_operation(
            caller,
            handle,
            goal,
            true,
            |entry, saved, directory, verify_goal| {
                let previous = directory.read_record(&saved)?;
                let current = previous
                    .as_ref()
                    .map(|stored| stored.record.snapshot.clone())
                    .unwrap_or_else(|| Snapshot::empty(&saved));
                if current.request_id.as_deref() == Some(input.request_id.as_str()) {
                    // A copied record's request was made for another folder.
                    let previous = previous
                        .as_ref()
                        .filter(|stored| !stored.copied)
                        .ok_or(CriteriaError::Stale)?;
                    if current.criteria != input.criteria
                        || previous.record.base_revision != input.expected_revision
                    {
                        return Err(CriteriaError::Stale);
                    }
                    directory.abandon_staging()?;
                    previous
                        .file
                        .sync_all()
                        .map_err(|_| CriteriaError::Unknown)?;
                    directory
                        .file
                        .sync_all()
                        .map_err(|_| CriteriaError::Unknown)?;
                    let record = directory
                        .verify_record(&saved, Some(previous))
                        .map_err(|_| CriteriaError::Unknown)?;
                    return Ok(Receipt::new(handle, entry, &saved, record));
                }
                if input.expected_revision != current.revision {
                    return Err(CriteriaError::Stale);
                }
                if input.criteria.is_none() && current.criteria.is_none() {
                    return Err(CriteriaError::Validation);
                }
                let next = Record {
                    version: RECORD_VERSION,
                    profile: directory.profile.clone(),
                    goal_created_at: saved.created_at.clone(),
                    base_revision: current.revision,
                    snapshot: Snapshot {
                        goal_id: saved.id.clone(),
                        revision: Uuid::new_v4().to_string(),
                        request_id: Some(input.request_id),
                        criteria: input.criteria,
                    },
                };
                next.validate(&saved)?;
                let record = directory.publish(&saved, previous.as_ref(), &next, verify_goal)?;
                Ok(Receipt::new(handle, entry, &saved, Some(record)))
            },
        )
    }

    /// Do not disclose a computed result after a transfer, changed goal or record.
    /// The snapshot is encoded for IPC while the same authority and record are held.
    pub(crate) fn release_criteria(
        &self,
        caller: &Caller,
        receipt: &Receipt,
    ) -> Result<tauri::ipc::Response, CriteriaError> {
        self.criteria_operation(
            caller,
            receipt.entry,
            receipt.goal.id,
            false,
            |entry, saved, directory, _| {
                if !Arc::ptr_eq(&entry.goal, &receipt.goal) {
                    return Err(CriteriaError::Unavailable);
                }
                directory.verify_record(&saved, receipt.record.as_ref())?;
                let encoded = serde_json::to_string(&Reply {
                    snapshot: &receipt.snapshot,
                    copied: receipt.copied.as_ref(),
                })
                .map_err(|_| CriteriaError::Unavailable)?;
                Ok(tauri::ipc::Response::new(encoded))
            },
        )
    }
}
