//! Immutable personal receipts in the writing directory lent by the enrollment owner.
use super::{AssessInput, Error, Receipt, Result, digest, wire};
use crate::recorded_object::RecordedObject;
#[cfg(all(target_os = "linux", feature = "protected-employer-discovery"))]
use crate::saved_goal_entries::HeldAssessmentPublication;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::{
    ffi::{CStr, CString},
    fs::{self, File, Metadata},
    io::{self, Read, Write},
    os::{
        fd::{AsRawFd, FromRawFd},
        unix::{
            ffi::OsStrExt,
            fs::{MetadataExt, OpenOptionsExt},
        },
    },
    time::UNIX_EPOCH,
};
use uuid::Uuid;

const VERSION: u8 = 1;
const MAX_RECORD_BYTES: usize = 256 * 1024;
const MAX_SCOPE_BYTES: usize = 32 * 1024 * 1024;
const MAX_SCOPE_RECORDS: usize = 256;
const MAX_DIRECTORY_ENTRIES: usize = 8192;
const PAGE_SIZE: usize = 20;

#[derive(Clone, Copy, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Scope {
    pub applicant: Uuid,
    pub enrollment: Uuid,
    pub goal: Uuid,
}

impl Scope {
    fn validate(self) -> Result<()> {
        if self.applicant.is_nil() || self.enrollment.is_nil() || self.goal.is_nil() {
            return Err(Error::InvalidRequest);
        }
        Ok(())
    }
}

pub(super) type Page = Batch<Receipt>;

pub(super) struct Batch<T> {
    pub rows: Vec<T>,
    pub next: Option<Uuid>,
}

pub(super) fn check(
    root: &File,
    scope: Scope,
    input: &AssessInput,
    current: impl Fn() -> Result<()>,
    validate: impl Fn(&Receipt, RootNumbers) -> Result<()>,
) -> Result<Option<Receipt>> {
    let request = wire(input)?;
    Store::new(root, scope, false, current)?.check_receipt(input, &request, validate)
}

#[cfg(all(target_os = "linux", feature = "protected-employer-discovery"))]
pub(super) fn check_held(
    root: &File,
    grant: &HeldAssessmentPublication<'_>,
    scope: Scope,
    input: &AssessInput,
    current: impl Fn() -> Result<()>,
    validate: impl Fn(&Receipt, RootNumbers) -> Result<()>,
) -> Result<Option<Receipt>> {
    let request = wire(input)?;
    Store::from_held(root, grant, scope, false, current)?.check_receipt(input, &request, validate)
}

#[cfg(not(feature = "protected-employer-discovery"))]
pub(super) fn publish(
    root: &File,
    scope: Scope,
    receipt: Receipt,
    assessed_at: i64,
    current: impl Fn() -> Result<()>,
    validate: impl Fn(&Receipt, RootNumbers) -> Result<()>,
) -> Result<Receipt> {
    Store::new(root, scope, true, current)?.publish_receipt(receipt, assessed_at, validate)
}

#[cfg(all(target_os = "linux", feature = "protected-employer-discovery"))]
pub(super) fn publish_held(
    root: &File,
    grant: &HeldAssessmentPublication<'_>,
    scope: Scope,
    receipt: Receipt,
    assessed_at: i64,
    current: impl Fn() -> Result<()>,
    validate: impl Fn(&Receipt, RootNumbers) -> Result<()>,
) -> Result<Receipt> {
    Store::from_held(root, grant, scope, true, current)?.publish_receipt(
        receipt,
        assessed_at,
        validate,
    )
}

pub(super) fn history(
    root: &File,
    scope: Scope,
    after: Option<Uuid>,
    current: impl Fn() -> Result<()>,
    validate: impl Fn(&Receipt, RootNumbers) -> Result<()>,
) -> Result<Page> {
    Store::new(root, scope, false, current)?.history(
        after,
        &|receipt, operation, assessed_at, recorded| {
            verify_receipt(receipt, scope, operation, assessed_at)?;
            validate(receipt, recorded)
        },
    )
}

fn verify_receipt(
    receipt: &Receipt,
    scope: Scope,
    operation: Uuid,
    assessed_at: i64,
) -> Result<()> {
    if receipt.decision.goal_id != scope.goal
        || receipt.decision.request.review.operation_id != operation
        || receipt.decision.personal.as_ref().map(|p| p.assessed_at) != Some(assessed_at)
    {
        return Err(Error::StoreUnavailable);
    }
    Ok(())
}

// Persist the physical inode with its birth time on filesystems that provide
// one. The caller separately joins the stronger original enrollment witness.
#[derive(Clone, Copy, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
struct Identity {
    principal: u32,
    device: u64,
    inode: u64,
    birth: Option<(u64, u32)>,
}

/// The writing folder's device and inode numbers, which a receipt's workspace
/// digest covers. A record is compared with the numbers it was written with.
pub(super) type RootNumbers = (u64, u64);

pub(super) fn root_numbers(meta: &Metadata) -> RootNumbers {
    let root = Identity::of(meta);
    (root.device, root.inode)
}

impl RecordedObject for Identity {
    fn is_same_object(&self, other: &Self) -> bool {
        (self.principal, self.inode, self.birth) == (other.principal, other.inode, other.birth)
    }
}

impl Identity {
    fn of(meta: &Metadata) -> Self {
        let device = meta.dev();
        #[cfg(test)]
        let device = crate::recorded_object::renumbered_disk::device(device);
        Self {
            principal: meta.uid(),
            device,
            inode: meta.ino(),
            birth: meta
                .created()
                .ok()
                .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
                .map(|time| (time.as_secs(), time.subsec_nanos())),
        }
    }
}

#[derive(Clone, Copy, Eq, PartialEq)]
struct Snapshot {
    identity: Identity,
    bytes: usize,
    changed: (i64, i64),
    modified: (i64, i64),
}

impl Snapshot {
    fn read(file: &File, links: u64) -> Result<Self> {
        let meta = private_metadata(file, false, links)?;
        let bytes = usize::try_from(meta.len()).map_err(|_| Error::StoreUnavailable)?;
        if bytes > MAX_RECORD_BYTES {
            return Err(Error::StoreUnavailable);
        }
        Ok(Self {
            identity: Identity::of(&meta),
            bytes,
            changed: (meta.ctime(), meta.ctime_nsec()),
            modified: (meta.mtime(), meta.mtime_nsec()),
        })
    }
}

fn descriptor_path(file: &File) -> String {
    format!("/proc/self/fd/{}", file.as_raw_fd())
}

fn private_metadata(file: &File, directory: bool, links: u64) -> Result<Metadata> {
    let meta = file.metadata().map_err(unavailable)?;
    let uid = unsafe { libc::geteuid() };
    if meta.uid() != uid
        || meta.mode() & 0o7777 != if directory { 0o700 } else { 0o600 }
        || if directory {
            !meta.is_dir()
        } else {
            !meta.is_file() || meta.nlink() != links
        }
    {
        return Err(Error::StoreUnavailable);
    }
    let path = CString::new(descriptor_path(file)).map_err(|_| Error::StoreUnavailable)?;
    let names = [c"system.posix_acl_access", c"system.posix_acl_default"];
    for name in &names[..if directory { 2 } else { 1 }] {
        let found =
            unsafe { libc::getxattr(path.as_ptr(), name.as_ptr(), std::ptr::null_mut(), 0) };
        if found >= 0
            || !matches!(
                io::Error::last_os_error().raw_os_error(),
                Some(libc::ENODATA | libc::ENOTSUP)
            )
        {
            return Err(Error::StoreUnavailable);
        }
    }
    Ok(meta)
}

fn unavailable(_: io::Error) -> Error {
    Error::StoreUnavailable
}

fn unknown(_: io::Error) -> Error {
    Error::WriteOutcomeUnknown
}

fn open_at(root: &File, name: &CStr, flags: i32, mode: libc::mode_t) -> io::Result<File> {
    let fd = unsafe {
        libc::openat(
            root.as_raw_fd(),
            name.as_ptr(),
            flags | libc::O_CLOEXEC,
            mode,
        )
    };
    if fd < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(unsafe { File::from_raw_fd(fd) })
}

#[cfg(any(
    test,
    all(target_os = "linux", feature = "protected-employer-discovery")
))]
fn clone_held_directory(original: &File, held: &File) -> Result<(File, Identity)> {
    let identity = Identity::of(&private_metadata(original, true, 0)?);
    if Identity::of(&private_metadata(held, true, 0)?) != identity {
        return Err(Error::StoreUnavailable);
    }
    Ok((held.try_clone().map_err(unavailable)?, identity))
}

fn prefix(scope: Scope) -> Result<String> {
    Ok(format!(
        "personal-assessment-v{VERSION}-{}-",
        digest(&("personal-assessment", VERSION, scope))?
    ))
}

fn leaf_name(scope: Scope, operation: Uuid) -> Result<String> {
    if operation.is_nil() {
        return Err(Error::InvalidRequest);
    }
    Ok(format!("{}{operation}.json", prefix(scope)?))
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Body<T> {
    version: u8,
    scope: Scope,
    root: Identity,
    file: Identity,
    operation: Uuid,
    assessed_at: i64,
    payload: T,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Envelope<T> {
    body: Body<T>,
    digest: String,
}

struct Loaded<T> {
    payload: T,
    digest: String,
    snapshot: Snapshot,
    file: File,
}

type Entries<T> = Vec<(Uuid, Loaded<T>)>;

// Standalone access owns its independent flock. A held visit shares the
// description locked by its owner and only closes its duplicate on drop.
struct Store<'a, C> {
    original: &'a File,
    root: File,
    identity: Identity,
    scope: Scope,
    exclusive: bool,
    current: C,
}

impl<'a, C: Fn() -> Result<()>> Store<'a, C> {
    fn new(original: &'a File, scope: Scope, exclusive: bool, current: C) -> Result<Self> {
        scope.validate()?;
        let identity = Identity::of(&private_metadata(original, true, 0)?);
        let root = open_at(
            original,
            c".",
            libc::O_RDONLY | libc::O_DIRECTORY | libc::O_NOFOLLOW,
            0,
        )
        .map_err(unavailable)?;
        let lock = if exclusive {
            libc::LOCK_EX
        } else {
            libc::LOCK_SH
        };
        if unsafe { libc::flock(root.as_raw_fd(), lock | libc::LOCK_NB) } != 0 {
            return Err(Error::StoreUnavailable);
        }
        let store = Self {
            original,
            root,
            identity,
            scope,
            exclusive,
            current,
        };
        store.rejoin()?;
        Ok(store)
    }

    #[cfg(all(target_os = "linux", feature = "protected-employer-discovery"))]
    fn from_held(
        original: &'a File,
        grant: &'a HeldAssessmentPublication<'_>,
        scope: Scope,
        exclusive: bool,
        current: C,
    ) -> Result<Store<'a, impl Fn() -> Result<()> + 'a>>
    where
        C: 'a,
    {
        scope.validate()?;
        let qualify = move || {
            if !grant.matches(scope.applicant, scope.enrollment, scope.goal) || !grant.current() {
                return Err(Error::StoreUnavailable);
            }
            Ok(())
        };
        qualify()?;
        let (root, identity) = clone_held_directory(original, grant.directory())?;
        let store = Store {
            original,
            root,
            identity,
            scope,
            exclusive,
            current: move || {
                qualify()?;
                current()
            },
        };
        store.rejoin()?;
        Ok(store)
    }

    fn check_receipt(
        &self,
        input: &AssessInput,
        request: &str,
        validate: impl Fn(&Receipt, RootNumbers) -> Result<()>,
    ) -> Result<Option<Receipt>> {
        self.check(
            input.review.operation_id,
            &|receipt, operation, assessed_at, recorded| {
                verify_receipt(receipt, self.scope, operation, assessed_at)?;
                validate(receipt, recorded)
            },
            |receipt| Ok(wire(&receipt.decision.request)? == request),
        )
    }

    fn publish_receipt(
        &self,
        receipt: Receipt,
        assessed_at: i64,
        validate: impl Fn(&Receipt, RootNumbers) -> Result<()>,
    ) -> Result<Receipt> {
        self.publish(
            receipt.decision.request.review.operation_id,
            receipt,
            assessed_at,
            &|receipt, operation, time, recorded| {
                verify_receipt(receipt, self.scope, operation, time)?;
                validate(receipt, recorded)
            },
            |first, second| Ok(wire(&first.decision.request)? == wire(&second.decision.request)?),
        )
    }

    fn rejoin(&self) -> Result<()> {
        (self.current)()?;
        if Identity::of(&private_metadata(self.original, true, 0)?) != self.identity
            || Identity::of(&private_metadata(&self.root, true, 0)?) != self.identity
        {
            return Err(Error::StoreUnavailable);
        }
        Ok(())
    }

    fn name(&self, operation: Uuid) -> Result<CString> {
        CString::new(leaf_name(self.scope, operation)?).map_err(|_| Error::StoreUnavailable)
    }

    // O_PATH lets us refuse a substituted symlink, FIFO or device before ever
    // opening it for data. Reopen only this descriptor's verified regular file.
    fn named(&self, operation: Uuid) -> Result<Option<File>> {
        match open_at(
            &self.root,
            &self.name(operation)?,
            libc::O_PATH | libc::O_NOFOLLOW,
            0,
        ) {
            Ok(file) => Ok(Some(file)),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(_) => Err(Error::StoreUnavailable),
        }
    }

    fn read<T: DeserializeOwned + Serialize>(
        &self,
        operation: Uuid,
        validate: &impl Fn(&T, Uuid, i64, RootNumbers) -> Result<()>,
    ) -> Result<Option<Loaded<T>>> {
        let Some(named) = self.named(operation)? else {
            return Ok(None);
        };
        let snapshot = Snapshot::read(&named, 1)?;
        let mut file = fs::OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOATIME)
            .open(descriptor_path(&named))
            .map_err(unavailable)?;
        if Snapshot::read(&file, 1)? != snapshot {
            return Err(Error::StoreUnavailable);
        }
        let mut raw = Vec::new();
        (&mut file)
            .take(MAX_RECORD_BYTES as u64 + 1)
            .read_to_end(&mut raw)
            .map_err(unavailable)?;
        if raw.len() != snapshot.bytes || Snapshot::read(&file, 1)? != snapshot {
            return Err(Error::StoreUnavailable);
        }
        let record: Envelope<T> =
            serde_json::from_slice(&raw).map_err(|_| Error::StoreUnavailable)?;
        if record.body.version != VERSION
            || record.body.scope != self.scope
            || !record.body.root.is_same_object(&self.identity)
            || !record.body.file.is_same_object(&snapshot.identity)
            || record.body.operation != operation
            || digest(&record.body)? != record.digest
            || wire(&record)?.as_bytes() != raw.as_slice()
        {
            return Err(Error::StoreUnavailable);
        }
        let recorded = (record.body.root.device, record.body.root.inode);
        validate(
            &record.body.payload,
            operation,
            record.body.assessed_at,
            recorded,
        )
        .map_err(|_| Error::StoreUnavailable)?;
        Ok(Some(Loaded {
            payload: record.body.payload,
            digest: record.digest,
            snapshot,
            file,
        }))
    }

    fn confirm_name(&self, operation: Uuid, expected: Option<Snapshot>) -> Result<()> {
        let named = self
            .named(operation)?
            .map(|file| Snapshot::read(&file, 1))
            .transpose()?;
        if named != expected {
            return Err(Error::StoreUnavailable);
        }
        Ok(())
    }

    fn check<T: DeserializeOwned + Serialize>(
        &self,
        operation: Uuid,
        validate: &impl Fn(&T, Uuid, i64, RootNumbers) -> Result<()>,
        same: impl Fn(&T) -> Result<bool>,
    ) -> Result<Option<T>> {
        let found = self.read(operation, validate)?;
        self.rejoin()?;
        self.confirm_name(operation, found.as_ref().map(|row| row.snapshot))?;
        let Some(found) = found else { return Ok(None) };
        if !same(&found.payload)? {
            return Err(Error::RequestConflict);
        }
        // Check may settle an earlier interrupted sync using the same existing
        // file and directory. No bytes or directory entries are changed.
        found.file.sync_all().map_err(unknown)?;
        self.root.sync_all().map_err(unknown)?;
        self.rejoin()?;
        self.confirm_name(operation, Some(found.snapshot))?;
        Ok(Some(found.payload))
    }

    fn operations(&self, reserve_one: bool) -> Result<Vec<Uuid>> {
        let prefix = prefix(self.scope)?;
        let bound = if reserve_one {
            MAX_DIRECTORY_ENTRIES - 1
        } else {
            MAX_DIRECTORY_ENTRIES
        };
        let mut operations = Vec::new();
        for (index, entry) in fs::read_dir(descriptor_path(&self.root))
            .map_err(unavailable)?
            .enumerate()
        {
            if index >= bound {
                return Err(Error::StoreUnavailable);
            }
            let entry = entry.map_err(unavailable)?;
            let name = entry.file_name();
            let Some(suffix) = name.as_bytes().strip_prefix(prefix.as_bytes()) else {
                continue;
            };
            let operation = std::str::from_utf8(suffix)
                .ok()
                .and_then(|n| n.strip_suffix(".json"))
                .and_then(|n| Uuid::parse_str(n).ok())
                .filter(|id| !id.is_nil())
                .ok_or(Error::StoreUnavailable)?;
            if leaf_name(self.scope, operation)?.as_bytes() != name.as_bytes()
                || operations.len() >= MAX_SCOPE_RECORDS
            {
                return Err(Error::StoreUnavailable);
            }
            operations.push(operation);
        }
        operations.sort_unstable();
        if operations.windows(2).any(|pair| pair[0] == pair[1]) {
            return Err(Error::StoreUnavailable);
        }
        Ok(operations)
    }

    fn load_scope<T: DeserializeOwned + Serialize>(
        &self,
        validate: &impl Fn(&T, Uuid, i64, RootNumbers) -> Result<()>,
    ) -> Result<(Entries<T>, usize)> {
        let operations = self.operations(false)?;
        let mut bytes = 0;
        let mut rows = Vec::new();
        for operation in operations {
            let found = self
                .read(operation, validate)?
                .ok_or(Error::StoreUnavailable)?;
            bytes += found.snapshot.bytes;
            if bytes > MAX_SCOPE_BYTES {
                return Err(Error::StoreUnavailable);
            }
            rows.push((operation, found));
        }
        Ok((rows, bytes))
    }

    fn confirm_scope<T>(&self, rows: &Entries<T>, reserve_one: bool) -> Result<()> {
        self.rejoin()?;
        if !self
            .operations(reserve_one)?
            .iter()
            .copied()
            .eq(rows.iter().map(|(operation, _)| *operation))
        {
            return Err(Error::StoreUnavailable);
        }
        for (operation, found) in rows {
            self.confirm_name(*operation, Some(found.snapshot))?;
        }
        Ok(())
    }

    fn history<T: DeserializeOwned + Serialize>(
        &self,
        after: Option<Uuid>,
        validate: &impl Fn(&T, Uuid, i64, RootNumbers) -> Result<()>,
    ) -> Result<Batch<T>> {
        let (rows, _) = self.load_scope(validate)?;
        self.confirm_scope(&rows, false)?;
        let start = match after {
            Some(after) => {
                rows.binary_search_by_key(&after, |(operation, _)| *operation)
                    .map_err(|_| Error::ReviewUnavailable)?
                    + 1
            }
            None => 0,
        };
        // All scoped rows must have intact content and durable original names
        // before any single page can be returned.
        if !rows.is_empty() {
            for (_, row) in &rows {
                row.file.sync_all().map_err(unavailable)?;
            }
            self.root.sync_all().map_err(unavailable)?;
        }
        self.confirm_scope(&rows, false)?;
        let next = if rows.len() > start + PAGE_SIZE {
            Some(rows[start + PAGE_SIZE - 1].0)
        } else {
            None
        };
        let rows = rows
            .into_iter()
            .skip(start)
            .take(PAGE_SIZE)
            .map(|(_, row)| row.payload)
            .collect();
        Ok(Batch { rows, next })
    }

    fn publish<T: DeserializeOwned + Serialize>(
        &self,
        operation: Uuid,
        payload: T,
        assessed_at: i64,
        validate: &impl Fn(&T, Uuid, i64, RootNumbers) -> Result<()>,
        same: impl Fn(&T, &T) -> Result<bool>,
    ) -> Result<T> {
        self.publish_with_sync(
            operation,
            payload,
            assessed_at,
            validate,
            same,
            File::sync_all,
        )
    }

    fn publish_with_sync<T: DeserializeOwned + Serialize>(
        &self,
        operation: Uuid,
        payload: T,
        assessed_at: i64,
        validate: &impl Fn(&T, Uuid, i64, RootNumbers) -> Result<()>,
        same: impl Fn(&T, &T) -> Result<bool>,
        sync: impl Fn(&File) -> io::Result<()>,
    ) -> Result<T> {
        if !self.exclusive {
            return Err(Error::InvalidRequest);
        }
        if let Some(original) =
            self.check(operation, validate, |original| same(original, &payload))?
        {
            return Ok(original);
        }
        let root = (self.identity.device, self.identity.inode);
        validate(&payload, operation, assessed_at, root)?;
        let (mut rows, used) = self.load_scope(validate)?;
        if rows.len() >= MAX_SCOPE_RECORDS {
            return Err(Error::ReviewUnavailable);
        }
        self.confirm_scope(&rows, true)?;
        // An unnamed inode cannot masquerade as a saved decision even on an
        // interrupted write. An unsupported filesystem fails before a name exists.
        let mut staged = open_at(&self.root, c".", libc::O_TMPFILE | libc::O_RDWR, 0o600)
            .map_err(unavailable)?;
        if unsafe { libc::fchmod(staged.as_raw_fd(), 0o600) } != 0 {
            return Err(Error::StoreUnavailable);
        }
        let file = Snapshot::read(&staged, 0)?.identity;
        let body = Body {
            version: VERSION,
            scope: self.scope,
            root: self.identity,
            file,
            operation,
            assessed_at,
            payload,
        };
        let record = Envelope {
            digest: digest(&body)?,
            body,
        };
        let encoded = wire(&record)?;
        if encoded.len() > MAX_RECORD_BYTES || used + encoded.len() > MAX_SCOPE_BYTES {
            return Err(Error::ReviewUnavailable);
        }
        staged.write_all(encoded.as_bytes()).map_err(unavailable)?;
        sync(&staged).map_err(unavailable)?;
        let staged_meta = Snapshot::read(&staged, 0)?;
        if staged_meta.identity != file || staged_meta.bytes != encoded.len() {
            return Err(Error::StoreUnavailable);
        }
        self.confirm_scope(&rows, true)?;
        self.confirm_name(operation, None)?;
        // linkat is strictly no-replace. The source is this process's held
        // anonymous descriptor, not a filesystem name supplied by the caller.
        let source = CString::new(descriptor_path(&staged)).map_err(|_| Error::StoreUnavailable)?;
        let target = self.name(operation)?;
        // Scanning existing receipts can outlast the remaining source lifetime.
        // Confirm this applicant, posting and fact selection at publication.
        self.rejoin()?;
        // Directory verification may cross the earlier observation's expiry.
        (self.current)()?;
        if unsafe {
            libc::linkat(
                libc::AT_FDCWD,
                source.as_ptr(),
                self.root.as_raw_fd(),
                target.as_ptr(),
                libc::AT_SYMLINK_FOLLOW,
            )
        } != 0
        {
            if io::Error::last_os_error().kind() == io::ErrorKind::AlreadyExists {
                return self
                    .check(operation, validate, |original| {
                        same(original, &record.body.payload)
                    })?
                    .ok_or(Error::StoreUnavailable);
            }
            return Err(Error::WriteOutcomeUnknown);
        }
        sync(&staged).map_err(unknown)?;
        sync(&self.root).map_err(unknown)?;
        (|| -> Result<T> {
            let original = self
                .read(operation, validate)?
                .ok_or(Error::StoreUnavailable)?;
            if original.snapshot.identity != file || original.digest != record.digest {
                return Err(Error::StoreUnavailable);
            }
            let index = match rows.binary_search_by_key(&operation, |(id, _)| *id) {
                Err(index) => index,
                Ok(_) => return Err(Error::StoreUnavailable),
            };
            rows.insert(index, (operation, original));
            self.confirm_scope(&rows, false)?;
            Ok(rows.remove(index).1.payload)
        })()
        .map_err(|_| Error::WriteOutcomeUnknown)
    }
}

#[cfg(test)]
#[path = "personal_decision_store_tests.rs"]
mod tests;
