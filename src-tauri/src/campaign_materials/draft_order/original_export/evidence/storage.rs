//! Relative, owner-only evidence I/O. Never reopen the SQLite writer itself.
use super::records::{MAX_RECORD, Phase, Publication, Record, canonical, decode};
use super::{MaterialsOwner, ObjectWitness, Unconfirmed};
use crate::applicant_enrollment_bootstrap::linux::anchor::workspace_birth::MaterialsDirectoryCreation;
use std::{
    collections::BTreeSet,
    ffi::CStr,
    fs::{self, File},
    io::{self, Read, Write},
    os::fd::{AsRawFd, FromRawFd, IntoRawFd},
};

pub(super) const CONTROL: &CStr = c"saved-cv-materials";
pub(super) const STORE: &CStr = c"campaign-reviewed-materials.sqlite3";
const SIDECARS: [&CStr; 3] = [
    c"campaign-reviewed-materials.sqlite3-journal",
    c"campaign-reviewed-materials.sqlite3-wal",
    c"campaign-reviewed-materials.sqlite3-shm",
];

#[derive(Clone, Copy)]
pub(super) struct Names {
    pub(super) final_name: &'static CStr,
    pending: &'static CStr,
}

pub(super) const ORIGIN_RESERVED: Names = Names {
    final_name: c"origin-reserved.json",
    pending: c"origin-reserved.json.pending",
};
pub(super) const ORIGIN_SETTLED: Names = Names {
    final_name: c"origin-settled.json",
    pending: c"origin-settled.json.pending",
};
#[cfg(test)]
pub(super) const RESERVED: Names = Names {
    final_name: c"reserved.json",
    pending: c"reserved.json.pending",
};
#[cfg(test)]
pub(super) const CLAIMED: Names = Names {
    final_name: c"claimed.json",
    pending: c"claimed.json.pending",
};
#[cfg(test)]
pub(super) const COMPLETED: Names = Names {
    final_name: c"completed.json",
    pending: c"completed.json.pending",
};

pub(super) fn open_child(parent: &File, name: &CStr, flags: i32) -> io::Result<File> {
    // SAFETY: parent and name remain live through the native call. No symlink is followed.
    let fd = unsafe {
        libc::openat(
            parent.as_raw_fd(),
            name.as_ptr(),
            flags | libc::O_NOFOLLOW | libc::O_CLOEXEC | libc::O_NONBLOCK,
            0o600,
        )
    };
    if fd < 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: the successful call returned a new descriptor owned by this function.
    Ok(unsafe { File::from_raw_fd(fd) })
}

pub(in super::super) fn checked_close(file: File) -> Result<(), Unconfirmed> {
    // A close error is unconfirmed. Never retry a possibly reused descriptor.
    if unsafe { libc::close(file.into_raw_fd()) } != 0 {
        return Err(Unconfirmed);
    }
    Ok(())
}

pub(super) fn absent(parent: &File, name: &CStr) -> Result<(), Unconfirmed> {
    match open_child(parent, name, libc::O_PATH) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Ok(file) => {
            checked_close(file)?;
            Err(Unconfirmed)
        }
        Err(_) => Err(Unconfirmed),
    }
}

pub(super) fn sidecars_absent(workspace: &File) -> Result<(), Unconfirmed> {
    for name in SIDECARS {
        absent(workspace, name)?;
    }
    Ok(())
}

pub(super) fn store_absent(workspace: &File) -> Result<(), Unconfirmed> {
    absent(workspace, STORE)?;
    sidecars_absent(workspace)
}

pub(super) fn named_witness(
    parent: &File,
    name: &CStr,
    directory: bool,
) -> Result<ObjectWitness, Unconfirmed> {
    // O_PATH only observes the object. No SQLite data descriptor is opened or closed.
    let child = open_child(parent, name, libc::O_PATH)?;
    let witness = ObjectWitness::original(&child, directory);
    let closed = checked_close(child);
    let witness = witness?;
    closed?;
    Ok(witness)
}

pub(in super::super) fn store_current(
    owner: &MaterialsOwner<'_>,
    original: &ObjectWitness,
) -> Result<(), Unconfirmed> {
    let workspace = owner.directory();
    let child = open_child(workspace, STORE, libc::O_PATH)?;
    let current = (|| {
        if ObjectWitness::original(&child, false)? != *original {
            return Err(Unconfirmed);
        }
        owner.observe_materials_original(&child, false)?;
        if named_witness(workspace, STORE, false)? != *original {
            return Err(Unconfirmed);
        }
        Ok(())
    })();
    let closed = checked_close(child);
    current?;
    closed?;
    owner.recheck()
}

pub(super) fn directory_current(
    parent: &File,
    name: &CStr,
    directory: &File,
    witness: &ObjectWitness,
) -> Result<(), Unconfirmed> {
    if ObjectWitness::original(directory, true)? != *witness
        || named_witness(parent, name, true)? != *witness
    {
        return Err(Unconfirmed);
    }
    Ok(())
}

pub(super) fn open_directory(
    parent: &File,
    name: &CStr,
) -> Result<(File, ObjectWitness), Unconfirmed> {
    let child = open_child(parent, name, libc::O_DIRECTORY | libc::O_RDONLY)?;
    let witness = ObjectWitness::original(&child, true)?;
    directory_current(parent, name, &child, &witness)?;
    Ok((child, witness))
}

pub(super) fn new_directory(
    parent: &File,
    name: &CStr,
) -> Result<(File, ObjectWitness), Unconfirmed> {
    let mut creation = MaterialsDirectoryCreation::observe(parent, name)?;
    absent(parent, name)?;
    // SAFETY: the name is native and the held parent descriptor is live.
    if unsafe { libc::mkdirat(parent.as_raw_fd(), name.as_ptr(), 0o700) } != 0 {
        return Err(Unconfirmed);
    }
    let (child, witness) = open_directory(parent, name)?;
    creation.confirm()?;
    exact_names(&child, &[])?;
    child.sync_all()?;
    parent.sync_all()?;
    directory_current(parent, name, &child, &witness)?;
    creation.confirm()?;
    Ok((child, witness))
}

pub(super) fn names(directory: &File, limit: usize) -> Result<BTreeSet<String>, Unconfirmed> {
    let mut names = BTreeSet::new();
    for entry in fs::read_dir(format!("/proc/self/fd/{}", directory.as_raw_fd()))? {
        if names.len() >= limit {
            return Err(Unconfirmed);
        }
        let name = entry?.file_name().into_string().map_err(|_| Unconfirmed)?;
        if !names.insert(name) {
            return Err(Unconfirmed);
        }
    }
    Ok(names)
}

pub(super) fn exact_names(directory: &File, expected: &[Names]) -> Result<(), Unconfirmed> {
    let expected = expected
        .iter()
        .map(|name| {
            name.final_name
                .to_str()
                .map(str::to_owned)
                .map_err(|_| Unconfirmed)
        })
        .collect::<Result<BTreeSet<_>, _>>()?;
    if names(directory, expected.len())? != expected {
        return Err(Unconfirmed);
    }
    Ok(())
}

pub(super) fn read_publication(
    directory: &File,
    name: &CStr,
    owner: &MaterialsOwner<'_>,
    control: &ObjectWitness,
) -> Result<Publication, Unconfirmed> {
    read_record(directory, name, owner, control, true)
}

fn read_record(
    directory: &File,
    name: &CStr,
    owner: &MaterialsOwner<'_>,
    control: &ObjectWitness,
    immutable: bool,
) -> Result<Publication, Unconfirmed> {
    let reader = open_child(directory, name, libc::O_RDONLY)?;
    let read = (|| {
        let witness = ObjectWitness::original(&reader, false)?;
        if immutable {
            owner.observe_materials_original(&reader, true)?;
        }
        if reader.metadata()?.len() > MAX_RECORD as u64 {
            return Err(Unconfirmed);
        }
        let mut bytes = Vec::new();
        (&reader)
            .take(MAX_RECORD as u64 + 1)
            .read_to_end(&mut bytes)?;
        let record: Record = decode(&bytes)?;
        if !record.valid(owner.binding(), control, &witness)
            || ObjectWitness::original(&reader, false)? != witness
            || named_witness(directory, name, false)? != witness
        {
            return Err(Unconfirmed);
        }
        Ok(Publication::new(record, &bytes))
    })();
    let closed = checked_close(reader);
    let publication = read?;
    closed?;
    if named_witness(directory, name, false)? != publication.record.witness {
        return Err(Unconfirmed);
    }
    owner.recheck()?;
    Ok(publication)
}

pub(super) fn publish(
    directory: &File,
    names: Names,
    owner: &MaterialsOwner<'_>,
    control: &ObjectWitness,
    predecessor: &str,
    phase: Phase,
    guard: impl Fn() -> Result<(), Unconfirmed>,
) -> Result<Publication, Unconfirmed> {
    guard()?;
    absent(directory, names.pending)?;
    absent(directory, names.final_name)?;
    let mut writer = open_child(
        directory,
        names.pending,
        libc::O_CREAT | libc::O_EXCL | libc::O_WRONLY,
    )?;
    let written = (|| {
        let witness = ObjectWitness::original(&writer, false)?;
        let record = Record::new(
            owner.binding(),
            control,
            witness.clone(),
            predecessor,
            phase,
        );
        if !record.valid(owner.binding(), control, &witness) {
            return Err(Unconfirmed);
        }
        let bytes = canonical(&record)?;
        guard()?;
        writer.write_all(&bytes)?;
        writer.sync_all()?;
        if ObjectWitness::original(&writer, false)? != witness
            || named_witness(directory, names.pending, false)? != witness
        {
            return Err(Unconfirmed);
        }
        Ok(Publication::new(record, &bytes))
    })();
    let closed = checked_close(writer);
    let expected = written?;
    closed?;
    if read_record(directory, names.pending, owner, control, false)? != expected {
        return Err(Unconfirmed);
    }
    directory.sync_all()?;
    guard()?;
    absent(directory, names.final_name)?;
    // SAFETY: both names are fixed and belong to this same held original directory.
    if unsafe {
        libc::renameat2(
            directory.as_raw_fd(),
            names.pending.as_ptr(),
            directory.as_raw_fd(),
            names.final_name.as_ptr(),
            libc::RENAME_NOREPLACE,
        )
    } != 0
    {
        return Err(Unconfirmed);
    }
    directory.sync_all()?;
    absent(directory, names.pending)?;
    if read_publication(directory, names.final_name, owner, control)? != expected {
        return Err(Unconfirmed);
    }
    guard()?;
    Ok(expected)
}
