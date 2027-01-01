//! Whether only one account can write to a folder which the person chose or the
//! system made. Many Linux systems give each person a group of their own and
//! leave their folders writable by it. That is accepted only when the group is
//! established to be theirs alone: anything which cannot be established counts
//! as shared.
use std::{
    ffi::{CStr, CString},
    fs::{self, Metadata},
    os::unix::{ffi::OsStrExt, fs::MetadataExt},
    path::Path,
};

/// What the system says about one account and one group. A test gives its own.
pub struct AccountLists {
    /// `/etc/nsswitch.conf`.
    pub name_services: Option<String>,
    /// `/etc/passwd`.
    pub accounts: Option<String>,
    /// `/etc/group`.
    pub groups: Option<String>,
    /// Whether the directory service behind the `sss` source answers.
    pub directory_service_running: bool,
    /// The account's name as the system resolves its number.
    pub account_name: Option<String>,
    /// The group's name and listed members as the system resolves its number.
    pub group: Option<(String, Vec<String>)>,
}

/// Reads the lists about an account number and a group number.
pub type Lookup = fn(u32, u32) -> AccountLists;

/// Whether the permission bits and access control list of `folder` let no
/// account but `user` write to it.
pub fn only_owner_writes(folder: &Path, metadata: &Metadata, user: u32, lookup: Lookup) -> bool {
    let (mode, group) = (metadata.mode(), metadata.gid());
    mode & 0o002 == 0
        && (mode & 0o020 == 0
            || (group_is_theirs_alone(user, group, &lookup(user, group))
                && on_this_computer(folder)
                && access_list_adds_nobody(folder, user, group)))
}

/// The lists of this computer.
pub fn system_lists(user: u32, group: u32) -> AccountLists {
    AccountLists {
        name_services: fs::read_to_string("/etc/nsswitch.conf").ok(),
        accounts: fs::read_to_string("/etc/passwd").ok(),
        groups: fs::read_to_string("/etc/group").ok(),
        // Only a positive absence counts as not running.
        directory_service_running: !matches!(
            fs::symlink_metadata("/var/lib/sss/pipes/nss"),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound
        ),
        account_name: resolved_account(user),
        group: resolved_group(group),
    }
}

fn group_is_theirs_alone(user: u32, group: u32, lists: &AccountLists) -> bool {
    let (Some(name), Some((group_name, members))) = (&lists.account_name, &lists.group) else {
        return false;
    };
    group_name == name
        && members.iter().all(|member| member == name)
        && lists
            .name_services
            .as_deref()
            .is_some_and(|services| only_local_sources(services, lists.directory_service_running))
        && lists
            .accounts
            .as_deref()
            .is_some_and(|list| only_account_of_group(list, name, user, group))
        && lists
            .groups
            .as_deref()
            .is_some_and(|list| listed_alone(list, name, group))
}

fn only_local_sources(services: &str, directory_service_running: bool) -> bool {
    let (mut accounts, mut groups) = (false, false);
    for line in services.lines() {
        let line = line.split('#').next().unwrap_or_default();
        let Some((database, sources)) = line.split_once(':') else {
            continue;
        };
        let database = database.trim();
        if !matches!(database, "passwd" | "group" | "initgroups") {
            continue;
        }
        // An action such as [NOTFOUND=return] names no source.
        let mut action = false;
        let sources: String = sources
            .chars()
            .map(|character| {
                action |= character == '[';
                let kept = if action { ' ' } else { character };
                action &= character != ']';
                kept
            })
            .collect();
        let mut named = false;
        for source in sources.split_whitespace() {
            named = true;
            let local = matches!(
                source,
                "files" | "compat" | "systemd" | "altfiles" | "mymachines"
            ) || (source == "sss" && !directory_service_running);
            if !local {
                return false;
            }
        }
        accounts |= named && database == "passwd";
        groups |= named && database == "group";
    }
    accounts && groups
}

/// The fields of every entry, or nothing when any line cannot be understood.
/// A line which starts with + or - asks a directory service.
fn entries(list: &str, fields: usize) -> Option<Vec<Vec<&str>>> {
    list.lines()
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .map(|line| {
            let entry: Vec<_> = line.split(':').collect();
            (entry.len() == fields && !line.starts_with(['+', '-'])).then_some(entry)
        })
        .collect()
}

fn only_account_of_group(list: &str, name: &str, user: u32, group: u32) -> bool {
    let Some(entries) = entries(list, 7) else {
        return false;
    };
    let mut theirs = false;
    for entry in entries {
        let (Ok(number), Ok(primary)) = (entry[2].parse::<u32>(), entry[3].parse::<u32>()) else {
            return false;
        };
        if entry[0] == name {
            if number != user || primary != group {
                return false;
            }
            theirs = true;
        } else if primary == group {
            return false;
        }
    }
    theirs
}

fn listed_alone(list: &str, name: &str, group: u32) -> bool {
    let Some(entries) = entries(list, 4) else {
        return false;
    };
    let mut listed = false;
    for entry in entries {
        let Ok(number) = entry[2].parse::<u32>() else {
            return false;
        };
        if number != group {
            continue;
        }
        if entry[0] != name
            || entry[3]
                .split(',')
                .any(|member| !member.is_empty() && member != name)
        {
            return false;
        }
        listed = true;
    }
    listed
}

/// A network file system asks another computer who belongs to a group.
fn on_this_computer(folder: &Path) -> bool {
    let Ok(path) = CString::new(folder.as_os_str().as_bytes()) else {
        return false;
    };
    let mut found = std::mem::MaybeUninit::<libc::statfs>::uninit();
    if unsafe { libc::statfs(path.as_ptr(), found.as_mut_ptr()) } != 0 {
        return false;
    }
    // The number has a different integer type on each architecture.
    #[allow(clippy::unnecessary_cast)]
    let kind = unsafe { found.assume_init() }.f_type as u64 & 0xffff_ffff;
    matches!(
        kind,
        0xEF53 // ext2, ext3 and ext4
            | 0x9123_683E // btrfs
            | 0x5846_5342 // XFS
            | 0x0102_1994 // tmpfs
            | 0xF2F5_2010 // F2FS
            | 0x2FC1_2FC1 // ZFS
            | 0xCA45_1A4E // bcachefs
            | 0xF15F // eCryptfs
    )
}

fn access_list_adds_nobody(folder: &Path, user: u32, group: u32) -> bool {
    let Ok(path) = CString::new(folder.as_os_str().as_bytes()) else {
        return false;
    };
    let mut list = [0_u8; 4096];
    let length = unsafe {
        libc::getxattr(
            path.as_ptr(),
            c"system.posix_acl_access".as_ptr(),
            list.as_mut_ptr().cast(),
            list.len(),
        )
    };
    match usize::try_from(length) {
        Ok(length) => entries_add_nobody(&list[..length], user, group),
        Err(_) => matches!(
            std::io::Error::last_os_error().raw_os_error(),
            Some(libc::ENODATA | libc::ENOTSUP)
        ),
    }
}

/// The kernel's form of a POSIX access control list: a version, then a tag, the
/// permissions and a number for every entry.
fn entries_add_nobody(list: &[u8], user: u32, group: u32) -> bool {
    const NAMED_USER: u16 = 0x02;
    const NAMED_GROUP: u16 = 0x08;
    const MASK: u16 = 0x10;
    const WRITE: u16 = 0x02;
    let Some((version, entries)) = list.split_first_chunk::<4>() else {
        return false;
    };
    let (entries, rest) = entries.as_chunks::<8>();
    if u32::from_le_bytes(*version) != 2 || !rest.is_empty() {
        return false;
    }
    let entries: Vec<_> = entries
        .iter()
        .map(|&[a, b, c, d, e, f, g, h]| {
            (
                u16::from_le_bytes([a, b]),
                u16::from_le_bytes([c, d]),
                u32::from_le_bytes([e, f, g, h]),
            )
        })
        .collect();
    let mask = entries
        .iter()
        .find(|entry| entry.0 == MASK)
        .map_or(WRITE, |entry| entry.1);
    entries.iter().all(|&(tag, permissions, number)| {
        let writes = permissions & mask & WRITE != 0;
        match tag {
            NAMED_USER => !writes || number == user,
            NAMED_GROUP => !writes || number == group,
            // The owner, the owning group, the mask and everybody else are
            // told by the permission bits.
            0x01 | 0x04 | MASK | 0x20 => true,
            _ => false,
        }
    })
}

/// Call one of the system's lookups with a buffer which grows as it asks.
fn with_buffer<T>(
    mut call: impl FnMut(&mut [libc::c_char]) -> (libc::c_int, Option<T>),
) -> Option<T> {
    let mut size = 4096;
    while size <= 1 << 20 {
        let mut buffer = vec![0; size];
        let (status, found) = call(&mut buffer);
        if status != libc::ERANGE {
            return found.filter(|_| status == 0);
        }
        size *= 4;
    }
    None
}

/// # Safety
/// `text` must be null or point to a terminated string.
unsafe fn text(text: *const libc::c_char) -> Option<String> {
    (!text.is_null())
        .then(|| unsafe { CStr::from_ptr(text) }.to_str().ok())?
        .map(str::to_owned)
}

fn resolved_account(user: u32) -> Option<String> {
    with_buffer(|buffer| {
        let mut entry = std::mem::MaybeUninit::<libc::passwd>::uninit();
        let mut result = std::ptr::null_mut();
        let status = unsafe {
            libc::getpwuid_r(
                user,
                entry.as_mut_ptr(),
                buffer.as_mut_ptr(),
                buffer.len(),
                &mut result,
            )
        };
        // The name points into the buffer, which is still held here.
        let name = (status == 0 && !result.is_null())
            .then(|| unsafe { text((*result).pw_name) })
            .flatten();
        (status, name)
    })
}

fn resolved_group(group: u32) -> Option<(String, Vec<String>)> {
    with_buffer(|buffer| {
        let mut entry = std::mem::MaybeUninit::<libc::group>::uninit();
        let mut result = std::ptr::null_mut();
        let status = unsafe {
            libc::getgrgid_r(
                group,
                entry.as_mut_ptr(),
                buffer.as_mut_ptr(),
                buffer.len(),
                &mut result,
            )
        };
        let found = (status == 0 && !result.is_null())
            .then(|| unsafe {
                let mut members = Vec::new();
                let mut member = (*result).gr_mem;
                while !member.is_null() && !(*member).is_null() {
                    members.push(text(*member)?);
                    member = member.add(1);
                }
                Some((text((*result).gr_name)?, members))
            })
            .flatten();
        (status, found)
    })
}

#[cfg(test)]
#[path = "only_owner_writes_tests.rs"]
mod tests;
